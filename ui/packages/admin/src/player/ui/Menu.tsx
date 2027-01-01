/** What can be done with something in the library, from its menu or its page. */
import { useState } from "react";
import {
  Disc3,
  ListMusic,
  ListPlus,
  ListStart,
  LogOut,
  Pencil,
  Play,
  Trash2,
  User,
  UserPlus,
  X,
} from "lucide-react";
import { ItemMenu, type MenuAction, type MenuPoint } from "@tonearm/design";
import { checkQueueSize, shuffled } from "../queue";
import type { BrowserPlayer } from "../index";
import type { Track } from "../client";
import { useApp, useCompact, type MenuTarget } from "./app";
import { errorText } from "./data";
import { canEdit, count } from "./text";

const FOLDER_PAGE = 5000;

async function readTracks(
  player: BrowserPlayer,
  target: MenuTarget,
  playback: boolean,
): Promise<Track[]> {
  const { library, playlists } = player.api;
  switch (target.kind) {
    case "track":
      return [target.track];
    case "album":
      return (await library.album(target.album.id)).tracks;
    case "artist":
      return library.artistTracks(target.artist.id);
    case "playlist":
      return (await playlists.get(target.playlist.id)).entries.flatMap((e) => e.track ?? []);
    case "folder": {
      const { rootId, path, trackCount, settings } = target.folder;
      // The listing counts the whole subtree. Only use it to rule out
      // playback when the playback selection includes every subfolder.
      if (playback && settings?.recursive !== false) checkQueueSize(trackCount);
      const all: Track[] = [];
      for (;;) {
        const page = await library.folderTracks(rootId, path, all.length, playback);
        if (playback) checkQueueSize(all.length + page.length);
        all.push(...page);
        if (page.length < FOLDER_PAGE) return all;
      }
    }
  }
}

export function nameOf(target: MenuTarget) {
  switch (target.kind) {
    case "track":
      return target.track.title;
    case "album":
      return target.album.title;
    case "artist":
      return target.artist.name;
    case "folder":
      return target.folder.name;
    case "playlist":
      return target.playlist.name;
  }
}

/** Reads everything in an album, artist, folder or playlist, then does something with it. */
export function useCollection() {
  const app = useApp();
  const [busy, setBusy] = useState(false);
  const tracksOf = (
    target: MenuTarget,
    then: "play" | "next" | "end" | "playlist",
    shuffle = target.kind === "folder" ? target.folder.settings?.shuffle : undefined,
  ) => {
    const name = nameOf(target);
    const act = (tracks: Track[]) => {
      if (!tracks.length) app.notify(`${name} has no tracks to play.`);
      else if (then === "play") app.play(tracks, 0, shuffle);
      else if (then === "playlist") app.playlist({ kind: "add", ids: tracks.map((t) => t.id) });
      else app.enqueue(shuffle ? shuffled(tracks) : tracks, then === "next", name);
    };
    // A track needs no reading, so its click still counts as one when playback starts.
    if (target.kind === "track") return act([target.track]);
    setBusy(true);
    readTracks(app.player, target, then !== "playlist")
      .then(act, (e: unknown) => app.notify(`Couldn't open ${name}: ${errorText(e)}`, "problem"))
      .finally(() => setBusy(false));
  };
  return { tracksOf, busy };
}

export interface OpenMenu {
  target: MenuTarget;
  at: MenuPoint;
}

export function LibraryMenu({ menu, onClose }: { menu: OpenMenu | null; onClose: () => void }) {
  const app = useApp();
  const compact = useCompact();
  const { tracksOf } = useCollection();
  // Keeps its content while it closes.
  const [shown, setShown] = useState(menu);
  if (menu && menu !== shown) setShown(menu);
  if (!shown) return null;
  const { target, at } = shown;
  const { nav, player } = app;

  const queue: MenuAction[] = [
    {
      label: "Play",
      icon: <Play size={18} />,
      onSelect: () =>
        target.kind === "track" && target.play ? target.play() : tracksOf(target, "play"),
    },
    { label: "Play next", icon: <ListStart size={18} />, onSelect: () => tracksOf(target, "next") },
    {
      label: "Add to queue",
      icon: <ListPlus size={18} />,
      onSelect: () => tracksOf(target, "end"),
    },
  ];
  const add: MenuAction = {
    label: "Add to playlist…",
    icon: <ListMusic size={18} />,
    onSelect: () => tracksOf(target, "playlist"),
  };
  const toArtist = (id: number): MenuAction => ({
    label: "Go to artist",
    icon: <User size={18} />,
    onSelect: () => nav.go({ page: "artist", id }),
  });

  let subtitle: string | undefined;
  let artwork: number | null | undefined;
  const groups: MenuAction[][] = [queue, [add]];
  switch (target.kind) {
    case "track": {
      const { track, remove } = target;
      subtitle = `${track.artist.name} · ${track.album.name}`;
      artwork = track.artworkId;
      groups.push([
        {
          label: "Go to album",
          icon: <Disc3 size={18} />,
          onSelect: () => nav.go({ page: "album", id: track.album.id }),
        },
        toArtist(track.artist.id),
      ]);
      if (remove)
        groups.push([{ label: "Remove from playlist", icon: <X size={18} />, onSelect: remove }]);
      break;
    }
    case "album":
      subtitle = target.album.artist.name;
      artwork = target.album.artwork?.id;
      groups.push([toArtist(target.album.artist.id)]);
      break;
    case "artist":
      subtitle = count(target.artist.trackCount, "track");
      artwork = target.artist.artworkId;
      break;
    case "playlist": {
      const { playlist } = target;
      subtitle = count(playlist.trackCount, "track");
      artwork = playlist.artworkIds[0];
      const manage: MenuAction[] = [];
      const step = (kind: "edit" | "share" | "delete" | "leave") => () =>
        app.playlist({ kind, playlist });
      if (canEdit(playlist))
        manage.push({
          label: "Edit name and description…",
          icon: <Pencil size={18} />,
          onSelect: step("edit"),
        });
      if (playlist.role === "owner")
        manage.push(
          { label: "Share…", icon: <UserPlus size={18} />, onSelect: step("share") },
          { label: "Delete…", icon: <Trash2 size={18} />, onSelect: step("delete") },
        );
      else manage.push({ label: "Leave…", icon: <LogOut size={18} />, onSelect: step("leave") });
      groups.push(manage);
      break;
    }
  }
  return (
    <ItemMenu
      open={!!menu}
      onClose={onClose}
      title={nameOf(target)}
      subtitle={subtitle}
      artUrl={player.api.art(artwork, 256)}
      seed={nameOf(target)}
      groups={groups}
      at={at}
      sheet={compact}
    />
  );
}
