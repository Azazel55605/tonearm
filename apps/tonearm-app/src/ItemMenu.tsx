/** The item menu: what can be done with a track, album, artist or folder. */
import {
  createContext,
  memo,
  useCallback,
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  BookOpen,
  Disc3,
  BookmarkPlus,
  Download,
  Folder as FolderIcon,
  Heart,
  Info,
  ListMusic,
  ListPlus,
  Pencil,
  Pin,
  Gauge,
  SlidersHorizontal,
  UserPlus,
  Users,
  LogOut,
  ListStart,
  Play,
  Shuffle,
  Trash2,
  User,
  Radio as RadioIcon,
  Blend,
  QrCode,
  Bookmark,
  FileDown,
  FolderInput,
  History as HistoryIcon,
  Tag,
} from "lucide-react";
import {
  Dialog,
  ItemMenu,
  MenuButton,
  TrackDetails,
  formatDuration,
  type MenuAction,
  type MenuPoint,
  type TrackDetailsData,
  type FavouriteState,
} from "@tonearm/design";
import {
  artUrl,
  trackArt,
  errorText,
  formatBadge,
  type Album,
  type Artist,
  type Folder,
  type FolderRef,
  type Track,
} from "./bridge";
import { isBroadcaster, providerName, sourceOf, type ProviderPlace } from "./providers";
import { personOf, type PersonRef } from "./AlbumCredits";
import { OpenReader } from "./AlbumReader";
import { ArchiveAttribution } from "./Attribution";
import { readerAlbum, type ReaderAlbum } from "./reader";
import { analysisDetails, useAnalysis } from "./analysis";
import { NEEDS_SERVER, serverSource, useLibrarySource, type LibrarySource } from "./sources";
import {
  playlistCount,
  playlistLength,
  canEdit,
  canManage,
  sharingText,
  type PlaylistScope,
  type PlaylistSummary,
} from "./playlists";
import type { StationSource } from "./radio";
import type { FavouriteKind } from "./listening";
import { useCardHost } from "./cardHost";
import type { CardSelection } from "./musicCards";
import { requestable } from "./roomApi";
import type { TagTarget } from "./personal";
import { scopeOf } from "./personalTools";
import { ItemTags } from "./Tags";
import { NotesSection } from "./Notes";
import {
  downloadKey,
  entryDone,
  entryTotal,
  useDownloadStore,
  useDownloads,
  useOpenDownloads,
  type DownloadEntry,
} from "./downloads";

export type MenuItem =
  /** `list` and `index`: Play starts at this track in the list it was opened from. */
  /** `quality`: a live station's page of qualities, for Choose quality. */
  | { kind: "track"; track: Track; list?: Track[]; index?: number; quality?: ProviderPlace }
  | { kind: "album"; album: Album }
  | { kind: "artist"; artist: Artist }
  | { kind: "folder"; folder: Folder }
  /** `editable`: false offline, when server playlists can't be changed. */
  | { kind: "playlist"; playlist: PlaylistSummary; scope: PlaylistScope; editable: boolean };

export interface MenuApi {
  open: (item: MenuItem, at: MenuPoint) => void;
  /** Does what the menu's Play does, for a button on the item itself. */
  play: (item: MenuItem) => void;
  /** Phone layout: menus open as sheets and track rows show only "⋯". */
  narrow: boolean;
}

const MenuContext = createContext<MenuApi | null>(null);

/** Opens item menus; null outside an `ItemMenuHost` (menus are then left out). */
export const useItemMenu = () => useContext(MenuContext);

export interface MenuHandlers {
  playTracks: (tracks: Track[], start: number) => void;
  enqueue: (tracks: Track[], where: "next" | "end") => void;
  openAlbum: (album: Album) => void;
  openArtist: (artist: Artist) => void;
  showFolder: (at: FolderRef) => void;
  /** Opens the artwork and booklet reader. */
  openReader?: ((album: ReaderAlbum) => void) | undefined;
  /** Opens a credited person. */
  openPerson?: ((person: PersonRef) => void) | undefined;
  /** Opens a YouTube Music album or artist for a streamed track. */
  openProvider?: (place: ProviderPlace) => void;
  /** Radio from an item: start it now, or save it as a station. */
  radio?: {
    /** The player takes commands. */
    ready: boolean;
    /** The connected synchronized group can't play radio. */
    blocked?: boolean;
    start: (source: StationSource) => void;
    save: (source: StationSource, name: string) => void;
    /** Server stations can't be saved while it can't be reached. */
    canSave: (library: PlaylistScope) => boolean;
  };
  /** Opens the mix builder with an item as its first source. */
  mix?: {
    build: (source: StationSource, name: string) => void;
    /** Server mixes can't be built while it can't be reached. */
    canBuild: (library: PlaylistScope) => boolean;
  };
  /** The scheduled station this player follows: its queue isn't ours to change. */
  following?: { name: string; request?: ((track: Track) => void) | undefined };
  /** Whether this is the playing track and its level comes from its ReplayGain tags. */
  replayGainApplied?: (track: Track) => boolean;
  /** Opens the ambient mixer with this sound's mix, to change or save it. */
  openAmbient?: (track: Track) => void;
  /** Makes a printable card for a server album or one of your playlists. */
  makeCard?: ((selection: CardSelection, title: string) => void) | undefined;
  /** Starts downloading; returns why it can't, if it can't. */
  download?: (item: MenuItem, tracks: Track[]) => Promise<void> | void;
  removeDownload?: (key: string) => void;
  /** Turns a rotating track into an ordinary download. */
  keepOffline?: (id: number) => Promise<void>;
  /** Opens the downloads activity panel. */
  showDownloads?: () => void;
  /** Tags, bookmarks and chapters. */
  personal?: {
    /** False while the item's library can't be reached. */
    ready: (scope: PlaylistScope) => boolean;
    tag: (item: TagTarget, scope: PlaylistScope, title: string) => void;
    marks: (track: Track) => void;
  };
  /** Files a playlist in one of your folders, or takes it out. */
  movePlaylist?: (scope: PlaylistScope, playlist: PlaylistSummary) => void;
  playlistHistory?: (scope: PlaylistScope, playlist: PlaylistSummary) => void;
  exportPlaylist?: (scope: PlaylistScope, playlist: PlaylistSummary) => void;
  /** Opens the playlist picker for these tracks. */
  addToPlaylist?: (tracks: Track[]) => void;
  playlistTracks?: (scope: PlaylistScope, id: string) => Promise<Track[]>;
  editPlaylist?: (scope: PlaylistScope, playlist: PlaylistSummary) => void;
  deletePlaylist?: (scope: PlaylistScope, playlist: PlaylistSummary) => void;
  /** Owners: who else can see or change a server playlist. */
  sharePlaylist?: (playlist: PlaylistSummary) => void;
  /** Stops seeing a server playlist someone shared with you. */
  leavePlaylist?: (playlist: PlaylistSummary) => void;
  /** The shared listening room open here: server tracks can be requested in it. */
  room?: { name: string; request: (track: Track) => void };
  /** The heart of a track, album or artist; leave out to hide the favourite item. */
  favourite?: (kind: FavouriteKind, id: number) => FavouriteState | undefined;
}

/** The item's download, if any, for the menu's Download action. */
export interface DownloadInfo {
  entry: DownloadEntry | undefined;
  /** 0–1 for an entry in progress. */
  progress: number;
  /** A track stored as part of another download. */
  storedElsewhere: boolean;
  /** A track dynamic downloads chose, saved or not. It can leave again unless it's kept. */
  rotating?: boolean;
}

const notDownloaded: DownloadInfo = { entry: undefined, progress: 0, storedElsewhere: false };

const count = (n: number, one: string, many: string) =>
  `${n.toLocaleString()} ${n === 1 ? one : many}`;

/** The Now playing details for a track. */
export function trackDetails(t: Track | null): TrackDetailsData {
  const tags = t?.recordingTags;
  const gain = t?.replayGain;
  const credits = [
    ["Composer", t?.composer],
    ["Lyricist", tags?.lyricist],
    ["Conductor", tags?.conductor],
    ["Arranger", tags?.arranger],
    ["Producer", tags?.producer],
    ["Engineer", tags?.engineer],
    ["Remixer", tags?.remixer],
  ] as const;
  return {
    title: t?.title ?? "",
    artist: t?.artist.name ?? "",
    album: t?.album.name ?? "",
    albumArtist: t?.albumArtist.name,
    year: t?.year ?? undefined,
    trackNumber: t?.trackNumber ?? undefined,
    discNumber: t?.discNumber ?? undefined,
    genre: t?.genre ?? undefined,
    people: t?.credits,
    credits: credits.flatMap(([role, name]) => (name ? [{ role, names: [name] }] : [])),
    recordingTags: tags,
    acoustidId: t?.acoustidId ?? undefined,
    hasAcoustidFingerprint: t?.hasAcoustidFingerprint,
    identificationSource: t?.identificationSource,
    identifiedAs:
      t?.identifiedTitle && (t.identifiedTitle !== t.title || t.identifiedArtist !== t.artist.name)
        ? [t.identifiedArtist, t.identifiedTitle].filter(Boolean).join(" · ")
        : undefined,
    levels: t?.loudness,
    musicBrainz:
      t?.musicbrainzRecordingId || t?.musicbrainzReleaseId
        ? {
            ...(t.musicbrainzRecordingId && { recordingId: t.musicbrainzRecordingId }),
            ...(t.musicbrainzReleaseId && { releaseId: t.musicbrainzReleaseId }),
          }
        : undefined,
    replayGain:
      gain && Object.values(gain).some((v) => v != null)
        ? {
            trackGainDb: gain.trackGain,
            albumGainDb: gain.albumGain,
            trackPeak: gain.trackPeak,
            albumPeak: gain.albumPeak,
          }
        : undefined,
    file: {
      // A streamed track's file name is only a decoder hint.
      path: t?.provider
        ? `Streamed from ${providerName[t.provider.provider]}`
        : t?.ambient
          ? "Made on this device"
          : (t?.fileName ?? ""),
      codec: t?.format.codec.toUpperCase() ?? "",
      container: t?.fileName.split(".").pop()?.toUpperCase() ?? "",
      sizeBytes: t?.fileSize ?? 0,
      bitrateKbps: t?.format.bitrateKbps ?? 0,
      sampleRate: t?.format.sampleRate ?? 0,
      bitDepth: t?.format.bitDepth ?? 0,
      channels: t?.format.channels ?? 0,
    },
  };
}

/** Title, subtitle and cover for the menu's header and the Info dialog. */
export function describe(item: MenuItem) {
  switch (item.kind) {
    case "track": {
      const t = item.track;
      return {
        title: t.title,
        subtitle: `${t.artist.name} · ${t.album.name}`,
        art: trackArt(t, 192),
        artworkId: t.artworkId,
        seed: `${t.albumArtist.name} — ${t.album.name}`,
      };
    }
    case "album": {
      const a = item.album;
      return {
        title: a.title,
        subtitle: a.year ? `${a.artist.name} · ${a.year}` : a.artist.name,
        art: artUrl(a.artwork?.id, 192),
        artworkId: a.artwork?.id ?? null,
        seed: `${a.artist.name} — ${a.title}`,
      };
    }
    case "artist": {
      const a = item.artist;
      return {
        title: a.name,
        subtitle: count(a.albumCount, "album", "albums"),
        art: artUrl(a.artworkId, 192),
        artworkId: a.artworkId,
        seed: a.name,
      };
    }
    case "folder": {
      const f = item.folder;
      return {
        title: f.name,
        subtitle: count(f.trackCount, "track", "tracks"),
        art: artUrl(f.artworkId, 192),
        artworkId: f.artworkId,
        seed: f.name,
      };
    }
    case "playlist": {
      const p = item.playlist;
      return {
        title: p.name,
        subtitle: `Playlist · ${playlistCount(p.trackCount)}`,
        art: artUrl(p.artworkIds[0], 192),
        artworkId: p.artworkIds[0] ?? null,
        seed: `Playlist ${p.name}`,
      };
    }
  }
}

/** Every track an item stands for, in playing order. */
export async function tracksOf(
  item: MenuItem,
  library: LibrarySource = serverSource,
): Promise<Track[]> {
  switch (item.kind) {
    case "track":
      return [item.track];
    case "album":
      return (await library.album(item.album.id)).tracks;
    case "artist":
      return library.artistTracks(item.artist.id);
    case "folder":
      return library.folderTracks(item.folder);
    case "playlist":
      throw new Error("Playlist tracks come from the playlist store.");
  }
}

export function shuffled<T>(items: T[], random = Math.random): T[] {
  const out = items.slice();
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [out[i], out[j]] = [out[j] as T, out[i] as T];
  }
  return out;
}

/** What playing or queueing a folder starts, with the server's defaults for it. */
export async function folderQueue(
  folder: Folder,
  library: LibrarySource,
  shuffle = library.kind === "server" && folder.settings?.shuffle,
): Promise<Track[]> {
  const tracks = await library.folderTracks(folder, library.kind === "server");
  return shuffle ? shuffled(tracks) : tracks;
}

/** The menu's actions for an item, in groups: playing, going somewhere, and the rest. */
export function menuActions(
  item: MenuItem,
  h: MenuHandlers,
  run: (failed: string, f: () => Promise<void>) => void,
  showInfo: () => void,
  dl: DownloadInfo = notDownloaded,
  library: LibrarySource = serverSource,
): MenuAction[][] {
  const { title } = describe(item);
  const offline = library.kind === "offline";
  const withTracks = (failed: string, use: (tracks: Track[]) => void | Promise<void>) => () =>
    run(failed, async () => {
      const tracks =
        item.kind === "playlist" && h.playlistTracks
          ? await h.playlistTracks(item.scope, item.playlist.id)
          : await tracksOf(item, library);
      if (!tracks.length) throw new Error("There's nothing to play here.");
      await use(tracks);
    });
  /** For playing and queueing: a folder brings its own order, recursion and shuffle. */
  const withQueue = (failed: string, use: (tracks: Track[]) => void, shuffle?: boolean) =>
    item.kind === "folder"
      ? () =>
          run(failed, async () => {
            const tracks = await folderQueue(item.folder, library, shuffle);
            if (!tracks.length) throw new Error("There's nothing to play here.");
            use(tracks);
          })
      : withTracks(failed, (tracks) => use(shuffle ? shuffled(tracks) : tracks));
  const queueing = h.following
    ? { disabled: true, hint: `Leave ${h.following.name} to change the queue` }
    : {};
  const play: MenuAction[] = [
    {
      label: "Play",
      icon: <Play size={16} />,
      onSelect:
        item.kind === "track"
          ? () =>
              item.list ? h.playTracks(item.list, item.index ?? 0) : h.playTracks([item.track], 0)
          : withQueue(`Couldn't play ${title}`, (t) => h.playTracks(t, 0)),
    },
    ...(item.kind === "track"
      ? []
      : [
          {
            label: "Shuffle",
            icon: <Shuffle size={16} />,
            onSelect: withQueue(`Couldn't shuffle ${title}`, (t) => h.playTracks(t, 0), true),
          },
        ]),
    {
      label: "Play next",
      icon: <ListStart size={16} />,
      ...queueing,
      onSelect: withQueue(`Couldn't queue ${title}`, (t) => h.enqueue(t, "next")),
    },
    {
      label: "Add to queue",
      icon: <ListPlus size={16} />,
      ...queueing,
      onSelect: withQueue(`Couldn't queue ${title}`, (t) => h.enqueue(t, "end")),
    },
  ];

  // Ambient sound made on this device: no library pages, hearts, downloads or
  // playlists. Saving it as a preset takes the heart's place.
  if (item.kind === "track" && item.track.ambient) {
    const t = item.track;
    return [
      play,
      [
        ...(h.openAmbient
          ? [
              {
                label: "Change or save in the mixer",
                icon: <SlidersHorizontal size={16} />,
                onSelect: () => h.openAmbient?.(t),
              },
            ]
          : []),
        { label: "Info", icon: <Info size={16} />, onSelect: showInfo },
      ],
    ];
  }

  // Streamed tracks: provider links instead of library pages; no files,
  // downloads or file playlists.
  const streamed = item.kind === "track" ? item.track.provider : undefined;
  if (item.kind === "track" && streamed) {
    const t = item.track;
    const go: MenuAction[] = [];
    // A server ambient mix: its recipe opens in the mixer; hearts and history still work.
    if (h.openAmbient && streamed.ambient)
      go.push({
        label: "Change or save in the mixer",
        icon: <SlidersHorizontal size={16} />,
        onSelect: () => h.openAmbient?.(t),
      });
    const quality = item.quality;
    if (h.openProvider && quality)
      go.push({
        label: "Choose quality",
        icon: <Gauge size={16} />,
        onSelect: () => h.openProvider?.(quality),
      });
    if (h.openProvider && streamed.albumId) {
      const id = streamed.albumId;
      go.push({
        label:
          streamed.provider === "podcasts"
            ? "Go to podcast"
            : isBroadcaster(streamed.provider)
              ? "Go to programme"
              : "Go to album",
        icon: <Disc3 size={16} />,
        onSelect: () =>
          h.openProvider?.({ provider: streamed.provider, kind: "album", id, title: t.album.name }),
      });
    }
    if (h.openProvider && streamed.artistId) {
      const id = streamed.artistId;
      go.push({
        label: "Go to artist",
        icon: <User size={16} />,
        onSelect: () =>
          h.openProvider?.({
            provider: streamed.provider,
            kind: "artist",
            id,
            title: t.artist.name,
          }),
      });
    }
    const heart = h.favourite?.("track", t.id);
    return [
      // A station plays on; queueing it next makes little sense but is allowed.
      play,
      go,
      [
        ...(heart
          ? [
              {
                label: heart.on ? "Remove from favourites" : "Add to favourites",
                icon: <Heart size={16} />,
                ...(heart.disabled ? { disabled: true, hint: heart.hint ?? NEEDS_SERVER } : {}),
                onSelect: heart.onToggle,
              },
            ]
          : []),
        { label: "Info", icon: <Info size={16} />, onSelect: showInfo },
      ],
    ];
  }

  const go: MenuAction[] = [];
  if (item.kind === "track") {
    const t = item.track;
    go.push({
      label: "Go to album",
      icon: <Disc3 size={16} />,
      onSelect: () =>
        run(`Couldn't open ${t.album.name}`, async () =>
          h.openAlbum(await library.album(t.album.id)),
        ),
    });
  }
  const artistId =
    item.kind === "track"
      ? item.track.albumArtist.id
      : item.kind === "album"
        ? item.album.artist.id
        : null;
  if (artistId !== null) {
    go.push({
      label: "Go to artist",
      icon: <User size={16} />,
      onSelect: () =>
        run("Couldn't open the artist", async () => h.openArtist(await library.artist(artistId))),
    });
  }
  if (item.kind === "album" && h.openReader)
    go.push({
      label: "Artwork & booklet",
      icon: <BookOpen size={16} />,
      onSelect: () => h.openReader?.(readerAlbum(item.album)),
    });
  if (item.kind === "track" || item.kind === "album") {
    go.push({
      label: "Show in folder",
      icon: <FolderIcon size={16} />,
      ...(offline && item.kind === "track" && !item.track.folder
        ? { disabled: true, hint: NEEDS_SERVER }
        : {}),
      onSelect: () =>
        run("Couldn't find the folder", async () => {
          const trackId =
            item.kind === "track"
              ? item.track.id
              : (await library.album(item.album.id)).tracks[0]?.id;
          if (trackId === undefined) throw new Error("This album has no tracks.");
          h.showFolder(await library.trackFolder(trackId));
        }),
    });
  }

  if (item.kind === "playlist") {
    const p = item.playlist;
    const locked = item.editable ? {} : { disabled: true, hint: NEEDS_SERVER };
    const server = item.scope === "server";
    if (h.editPlaylist && canEdit(p))
      go.push({
        label: "Edit name and description…",
        icon: <Pencil size={16} />,
        ...locked,
        onSelect: () => h.editPlaylist?.(item.scope, p),
      });
    if (h.sharePlaylist && server && canManage(p) && p.role)
      go.push({
        label: "Share…",
        icon: <UserPlus size={16} />,
        ...locked,
        onSelect: () => h.sharePlaylist?.(p),
      });
    for (const [label, icon, open] of [
      ["Move to folder…", <FolderInput key="move" size={16} />, h.movePlaylist],
      ["Version history…", <HistoryIcon key="history" size={16} />, h.playlistHistory],
      ["Export…", <FileDown key="export" size={16} />, h.exportPlaylist],
    ] as const)
      if (open) go.push({ label, icon, ...locked, onSelect: () => open(item.scope, p) });
    if (h.deletePlaylist && canManage(p))
      go.push({
        label: "Delete playlist…",
        icon: <Trash2 size={16} />,
        ...locked,
        onSelect: () => h.deletePlaylist?.(item.scope, p),
      });
    if (h.leavePlaylist && server && !canManage(p))
      go.push({
        label: "Leave playlist…",
        icon: <LogOut size={16} />,
        ...locked,
        onSelect: () => h.leavePlaylist?.(p),
      });
  }

  // Device music is already here; offline, only finished downloads can be removed.
  const downloads =
    library.kind === "device" || (item.kind === "playlist" && item.scope === "device")
      ? []
      : [downloadAction(item, h, dl, withTracks, run, offline)];
  const addTo: MenuAction[] =
    h.addToPlaylist && item.kind !== "playlist"
      ? [
          {
            label: "Add to playlist…",
            icon: <ListMusic size={16} />,
            ...(offline ? { disabled: true, hint: NEEDS_SERVER } : {}),
            onSelect: withTracks(`Couldn't add ${title} to a playlist`, (t) =>
              h.addToPlaylist?.(t),
            ),
          },
        ]
      : [];
  const tagged: [TagTarget, PlaylistScope] | null =
    item.kind === "track"
      ? [{ kind: "track", id: item.track.id }, scopeOf(item.track.id)]
      : item.kind === "album"
        ? [{ kind: "album", id: item.album.id }, scopeOf(item.album.id)]
        : item.kind === "playlist"
          ? [{ kind: "playlist", id: item.playlist.id }, item.scope]
          : null;
  const mine = h.personal;
  const personalActions: MenuAction[] = [];
  if (mine && tagged) {
    const [target, scope] = tagged;
    const away = mine.ready(scope) ? {} : { disabled: true, hint: NEEDS_SERVER };
    personalActions.push({
      label: "Tags…",
      icon: <Tag size={16} />,
      ...away,
      onSelect: () => mine.tag(target, scope, title),
    });
    if (item.kind === "track")
      personalActions.push({
        label: "Bookmarks and chapters…",
        icon: <Bookmark size={16} />,
        ...away,
        onSelect: () => mine.marks(item.track),
      });
  }
  const cardFor: CardSelection | null =
    item.kind === "album" && library.kind !== "device"
      ? { type: "album", id: item.album.id }
      : item.kind === "playlist" && item.scope === "server" && canManage(item.playlist)
        ? { type: "playlist", id: item.playlist.id }
        : null;
  const card: MenuAction[] =
    h.makeCard && cardFor
      ? [
          {
            label: "Make music card…",
            icon: <QrCode size={16} />,
            ...(offline || (item.kind === "playlist" && !item.editable)
              ? { disabled: true, hint: NEEDS_SERVER }
              : {}),
            onSelect: () => h.makeCard?.(cardFor, title),
          },
        ]
      : [];
  const favouriteTarget: [FavouriteKind, number] | null =
    item.kind === "track"
      ? ["track", item.track.id]
      : item.kind === "album"
        ? ["album", item.album.id]
        : item.kind === "artist"
          ? ["artist", item.artist.id]
          : null;
  const heart = favouriteTarget && h.favourite?.(favouriteTarget[0], favouriteTarget[1]);
  const favourite: MenuAction[] = heart
    ? [
        {
          label: heart.on ? "Remove from favourites" : "Add to favourites",
          icon: <Heart size={16} />,
          ...(heart.disabled ? { disabled: true, hint: heart.hint ?? NEEDS_SERVER } : {}),
          onSelect: heart.onToggle,
        },
      ]
    : [];
  // Radio from library music: the item's own library, which can differ from the output.
  const station: StationSource =
    item.kind === "playlist"
      ? { library: item.scope, seed: { kind: "playlist", id: item.playlist.id } }
      : {
          library: library.kind === "device" ? "device" : "server",
          seed:
            item.kind === "folder"
              ? { kind: "folder", rootId: item.folder.rootId, path: item.folder.path }
              : item.kind === "track"
                ? { kind: "track", id: item.track.id }
                : item.kind === "album"
                  ? { kind: "album", id: item.album.id }
                  : { kind: "artist", id: item.artist.id },
        };
  const radio = h.radio;
  const radioActions: MenuAction[] =
    radio && library.kind !== "offline"
      ? [
          {
            label: "Start radio",
            icon: <RadioIcon size={16} />,
            ...(radio.blocked
              ? { disabled: true, hint: "Not available in a synchronized group" }
              : radio.ready
                ? {}
                : { disabled: true, hint: "The player is starting" }),
            onSelect: () => radio.start(station),
          },
          {
            label: "Save station…",
            icon: <BookmarkPlus size={16} />,
            ...(radio.canSave(station.library) ? {} : { disabled: true, hint: NEEDS_SERVER }),
            onSelect: () => radio.save(station, title),
          },
        ]
      : [];
  const mix = h.mix;
  const mixActions: MenuAction[] =
    mix && library.kind !== "offline"
      ? [
          {
            label: "Build a mix from here",
            icon: <Blend size={16} />,
            ...(mix.canBuild(station.library) ? {} : { disabled: true, hint: NEEDS_SERVER }),
            onSelect: () => mix.build(station, title),
          },
        ]
      : [];
  const room = h.room;
  const request: MenuAction[] =
    room && item.kind === "track" && requestable(item.track) && !offline
      ? [
          {
            label: `Request in ${room.name}`,
            icon: <Users size={16} />,
            onSelect: () => room.request(item.track),
          },
        ]
      : [];
  const ask = h.following?.request;
  if (h.following && ask && item.kind === "track" && requestable(item.track) && !offline)
    request.push({
      label: `Request in ${h.following.name}`,
      icon: <RadioIcon size={16} />,
      onSelect: () => ask(item.track),
    });
  return [
    [...play, ...radioActions, ...mixActions],
    go,
    [
      ...request,
      ...favourite,
      ...addTo,
      ...personalActions,
      ...card,
      ...downloads,
      { label: "Info", icon: <Info size={16} />, onSelect: showInfo },
    ],
  ];
}

function downloadAction(
  item: MenuItem,
  h: MenuHandlers,
  dl: DownloadInfo,
  withTracks: (failed: string, use: (tracks: Track[]) => void | Promise<void>) => () => void,
  run: (failed: string, f: () => Promise<void>) => void,
  offline = false,
): MenuAction {
  const e = dl.entry;
  if (e?.state === "done")
    return {
      label: "Remove download",
      icon: <Trash2 size={16} />,
      onSelect: () => h.removeDownload?.(e.key),
    };
  if (e) {
    const label =
      e.state === "downloading"
        ? `Downloading… ${Math.round(dl.progress * 100)} %`
        : e.state === "waiting"
          ? "Waiting to download"
          : e.state === "paused"
            ? "Download paused"
            : "Download failed";
    return { label, icon: <Download size={16} />, onSelect: () => h.showDownloads?.() };
  }
  const keep = h.keepOffline;
  if (dl.rotating && keep && item.kind === "track")
    return {
      label: "Keep offline",
      icon: <Pin size={16} />,
      onSelect: () => run(`Couldn't keep ${item.track.title} offline`, () => keep(item.track.id)),
    };
  if (dl.storedElsewhere)
    return {
      label: "Downloaded",
      icon: <Download size={16} />,
      onSelect: () => {},
      disabled: true,
      hint: "Part of another download",
    };
  if (offline)
    return {
      label: "Download",
      icon: <Download size={16} />,
      onSelect: () => {},
      disabled: true,
      hint: NEEDS_SERVER,
    };
  return {
    label: "Download",
    icon: <Download size={16} />,
    onSelect: withTracks(`Couldn't download ${describe(item).title}`, (tracks) =>
      h.download?.(item, tracks),
    ),
  };
}

function Rows({ rows }: { rows: [string, ReactNode, boolean?][] }) {
  return (
    <div className="ta-details">
      <section className="ta-details__section">
        <dl>
          {rows.map(([term, value, data]) => (
            <div className="ta-details__row" key={term}>
              <dt>{term}</dt>
              <dd className={data ? "ta-data" : undefined}>{value}</dd>
            </div>
          ))}
        </dl>
      </section>
    </div>
  );
}

const length = (ms: number) => formatDuration(ms / 1000);

function TrackInfo({
  track,
  replayGainApplied,
  onPerson,
}: {
  track: Track;
  replayGainApplied: boolean;
  onPerson?: ((person: PersonRef) => void) | undefined;
}) {
  const source = useLibrarySource();
  // Streamed music has no local analysis.
  const analysis = useAnalysis(
    source.kind === "offline" || track.provider || track.ambient ? undefined : track.id,
  );
  const attribution = track.provider?.provider === "archive" ? sourceOf(track.id) : undefined;
  return (
    <>
      <TrackPersonal track={track} />
      <TrackDetails
        details={{ ...trackDetails(track), ...analysisDetails(analysis) }}
        replayGainApplied={replayGainApplied}
        onPerson={onPerson && ((credit) => onPerson(personOf(track, credit)))}
      />
      {attribution && <ArchiveAttribution source={attribution} />}
    </>
  );
}

/** Your tags and notes for a library track, above its details. */
export const TrackPersonal = memo(function TrackPersonal({ track }: { track: Track }) {
  // Streamed and generated tracks aren't library items.
  if (track.provider || track.ambient) return null;
  const item = { kind: "track" as const, id: track.id };
  return (
    <div className="app-track-personal" key={track.id}>
      <ItemTags item={item} scope={scopeOf(track.id)} title={track.title} />
      <NotesSection item={item} title={track.title} />
    </div>
  );
});

/** Opens a track's menu, for the title in Now playing. */
export function TrackMenuButton({ track }: { track: Track }) {
  const menu = useItemMenu();
  return (
    menu && (
      <MenuButton
        label={`More for ${track.title}`}
        onMenu={(at) => menu.open({ kind: "track", track }, at)}
      />
    )
  );
}

/** What the Info dialog shows for an item. */
export function ItemInfo({
  item,
  replayGainApplied = false,
  onPerson,
}: {
  item: MenuItem;
  /** For a track: it's playing at the level of its ReplayGain tags. */
  replayGainApplied?: boolean;
  onPerson?: ((person: PersonRef) => void) | undefined;
}) {
  switch (item.kind) {
    case "track":
      return (
        <TrackInfo track={item.track} replayGainApplied={replayGainApplied} onPerson={onPerson} />
      );
    case "album": {
      const a = item.album;
      const format = a.format
        ? [a.format.codec.toUpperCase(), formatBadge(a.format)].filter(Boolean).join(" · ")
        : null;
      return (
        <Rows
          rows={[
            ["Artist", a.artist.name],
            ...(a.year ? ([["Year", a.year, true]] as [string, ReactNode, boolean][]) : []),
            ["Tracks", a.trackCount, true],
            ["Length", length(a.durationMs), true],
            ...(format ? ([["Format", format, true]] as [string, ReactNode, boolean][]) : []),
          ]}
        />
      );
    }
    case "artist":
      return (
        <Rows
          rows={[
            ["Albums", item.artist.albumCount, true],
            ["Tracks", item.artist.trackCount, true],
          ]}
        />
      );
    case "folder":
      return (
        <Rows
          rows={[
            ["Location", item.folder.path || item.folder.name],
            ["Tracks", item.folder.trackCount, true],
          ]}
        />
      );
    case "playlist": {
      const p = item.playlist;
      return (
        <Rows
          rows={[
            ...(p.description ? ([["Description", p.description]] as [string, ReactNode][]) : []),
            ["Tracks", p.trackCount, true],
            ["Length", playlistLength(p.durationMs), true],
            ["Kept", item.scope === "server" ? "On the server" : "On this device"],
            ...(sharingText(p) ? ([["Sharing", sharingText(p)]] as [string, ReactNode][]) : []),
            ["Changed", new Date(p.updatedAt).toLocaleString()],
          ]}
        />
      );
    }
  }
}

/** Holds the one item menu and its Info and error dialogs; screens open it with `useItemMenu`. */
export function ItemMenuHost({
  trackSource,
  narrow,
  handlers,
  children,
}: {
  narrow: boolean;
  handlers: MenuHandlers;
  trackSource?: (id: number) => LibrarySource;
  children: ReactNode;
}) {
  // Kept after closing, so the compact menu closes in place and focus returns to the item.
  const [menu, setMenu] = useState<{ item: MenuItem; at: MenuPoint; open: boolean } | null>(null);
  const [info, setInfo] = useState<MenuItem | null>(null);
  const [failure, setFailure] = useState<{ title: string; message: string } | null>(null);
  const open = useCallback(
    (item: MenuItem, at: MenuPoint) => setMenu({ item, at, open: true }),
    [],
  );
  const playItem = useRef<(item: MenuItem) => void>(() => {});
  const play = useCallback((item: MenuItem) => playItem.current(item), []);
  const api = useMemo(() => ({ open, play, narrow }), [open, play, narrow]);

  const run = (failed: string, f: () => Promise<void>) => {
    f().catch((e: unknown) => setFailure({ title: failed, message: errorText(e) }));
  };
  const openReader = useContext(OpenReader);
  const store = useDownloadStore();
  const downloads = useDownloads();
  const showDownloads = useOpenDownloads();
  const cards = useCardHost();
  const allHandlers: MenuHandlers = {
    ...handlers,
    makeCard: cards?.make,
    openReader: openReader ?? undefined,
    download: (item, tracks) => {
      const { title, subtitle, artworkId, seed } = describe(item);
      return store.add(
        { key: downloadKey(item), kind: item.kind, title, subtitle, artworkId, seed },
        tracks,
      );
    },
    removeDownload: (key) => store.remove(key),
    keepOffline: (id) => store.pinDynamic(id),
    showDownloads: () => showDownloads?.(),
  };
  const downloadInfo = (item: MenuItem): DownloadInfo => {
    const entry = store.entry(downloadKey(item));
    const total = entry ? entryTotal(entry) : 0;
    return {
      entry,
      progress: entry && total ? entryDone(entry, downloads) / total : 0,
      storedElsewhere:
        !entry && item.kind === "track" && downloads.stored[item.track.id] !== undefined,
      rotating:
        item.kind === "track" &&
        downloads.entries.some(
          (e) => e.dynamicSource && e.tracks.some((t) => t.id === item.track.id),
        ),
    };
  };
  const activeLibrary = useLibrarySource();
  const library =
    menu?.item.kind === "track" && trackSource ? trackSource(menu.item.track.id) : activeLibrary;
  useLayoutEffect(() => {
    playItem.current = (item) =>
      menuActions(item, allHandlers, run, () => {}, notDownloaded, library)[0]?.[0]?.onSelect();
  });
  const shown = menu ? describe(menu.item) : null;
  const infoShown = info ? describe(info) : null;

  return (
    <MenuContext.Provider value={api}>
      {children}
      <ItemMenu
        open={menu?.open ?? false}
        onClose={() => setMenu((m) => m && { ...m, open: false })}
        title={shown?.title ?? ""}
        subtitle={shown?.subtitle}
        artUrl={shown?.art}
        seed={shown?.seed}
        at={menu?.at ?? null}
        sheet={narrow}
        groups={
          menu
            ? menuActions(
                menu.item,
                allHandlers,
                run,
                () => setInfo(menu.item),
                downloadInfo(menu.item),
                library,
              )
            : []
        }
      />
      <Dialog
        open={info !== null}
        onClose={() => setInfo(null)}
        title={infoShown?.title ?? ""}
        variant="sheet"
        swipeToClose
      >
        {info && (
          <ItemInfo
            item={info}
            replayGainApplied={info.kind === "track" && !!handlers.replayGainApplied?.(info.track)}
            onPerson={
              handlers.openPerson &&
              ((person) => {
                setInfo(null);
                handlers.openPerson?.(person);
              })
            }
          />
        )}
      </Dialog>
      <Dialog open={failure !== null} onClose={() => setFailure(null)} title={failure?.title ?? ""}>
        <p>{failure?.message}</p>
      </Dialog>
    </MenuContext.Provider>
  );
}
