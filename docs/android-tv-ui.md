# Android TV interface

The TV app has its own React shell. [tv/main.tsx](../apps/tonearm-app/src/tv/main.tsx)
mounts [TvApp](../apps/tonearm-app/src/tv/TvApp.tsx) with `remote.css` for focus
and `tv.css` for the layout. To try the screens in a desktop browser, run
`pnpm --filter @tonearm/app dev` and open `/tv.html` on the printed URL.
That preview uses [sample data](../apps/tonearm-app/src/tv/demo.ts).
Use a [TV test build](development.md#android-tv-test-builds) to check the
Android keyboard, folder picker and audio output.

## Startup

- The APK, package ID, server session, media service and player are shared.
  Kotlin checks TV mode or Leanback before Tauri starts. Rust selects
  [tv.html](../apps/tonearm-app/tv.html) for the existing `main` window after
  registering app state. A tablet in landscape still opens `index.html`.
  [appInfo()](../apps/tonearm-app/src/bridge.ts) also reports `television`.
- [tv/main.tsx](../apps/tonearm-app/src/tv/main.tsx) installs the remote,
  focus ring, design tokens and interaction handlers. Glass and grain default
  to off here. Explicit user choices survive. Put TV layout rules in `tv.css`.
- `TvApp` subscribes once through [useTvPlayer()](../apps/tonearm-app/src/tv/player.ts).
  [useTvBack](../apps/tonearm-app/src/tv/back.ts) handles the navigation stack.
  Popups close first. At the root, Android gets Back.
- Read `server.status()` from [bridge.ts](../apps/tonearm-app/src/bridge.ts).
  A null session can lead to sign-in or the device library. A saved session
  can be offline. Respect `offlineMode`. On sign-out call `server.disconnect()`,
  clear account-specific UI state and ignore late replies for the old account.

A signed-in listener can change **Settings → Connection → Offline mode**
without signing out. Streaming links to the switch while offline. Home
then offers Downloads alongside the device library. Library → Downloads
works in either mode and lists completed tracks for the current account.
Use `/tv.html?offline` to preview a saved offline session.

## Screens

Paths below are relative to [src/tv/](../apps/tonearm-app/src/tv/).
The side rail opens Home, Search, Library, Discover, Streaming, Ambient, Queue and Settings.

| UI location | Data and actions |
|---|---|
| `TvApp.tsx`, `TvStrip.tsx` | The shell remembers the session, source, navigation stack and last focused item per screen. The transport strip opens Now Playing. |
| `TvConnect.tsx` | Server address, username, password and certificate check. Use `tvTextField` for all three inputs. Submit `server.connect(url, username, password, checkCertificate)`. Keep certificate checking enabled by default. |
| `TvHome.tsx` | Continue playing from the local snapshot. Use `tvLibrary(scope).albums("added")` and `.recent()` for recently added and played rows. Skip missing history tracks. Account resume is `connect.list().then(d => d.resume)` and `connect.resume(saved.queue)` on selection. |
| `TvDeviceFolders.tsx` | Home and Settings expose local folder grants, rescans and removal. Adding a folder requires the system picker on the TV. |
| `TvLibrary.tsx` | Page albums, artists, an artist's albums, folder roots and children. Keep only the visible rows and a short buffer mounted. Save the row offset and selected ID for Back. |
| `TvCollection.tsx` | One reusable detail page for album, artist, folder, favourite tracks, playlist or mix. Play all, play from a row, play next or append. |
| `TvSearch.tsx` | Use `tvTextField("search", query, commit)`. Submit `tvLibrary(scope).search(query)` on Done. Render the returned artists, albums and tracks separately. |
| `TvDiscover.tsx`, `TvExplore.tsx` | Discovery, music map and music universe. |
| `TvStreaming.tsx`, `TvAmbient.tsx` | Online providers, ambient sounds and soundscapes. |
| `TvRoom.tsx`, `TvReader.tsx` | Listening Room and the album reader, also available from the collection page. |
| `TvNowPlaying.tsx` | Start with cover, artist, title, Signal Path, next track and transport. Load lyrics and the visualizer only while visible. Use a separate progress component for `useTvProgress()`. |
| `TvQueue.tsx` | Fetch `tvPlayer.queue(offset, limit)` around the current index. Use absolute queue positions as keys so duplicates work. Refresh on `playback.revision` changes. |
| `TvQueueSessions.tsx`, `TvScenes.tsx` | Saved queues and listening scenes. |
| `TvSettings.tsx` | Use `outputs.list()`, `outputs.select(id)`, `outputs.onAndroidChange(refresh)`, `sound.get()`, `sleep.get()` and `connect.settings()` on demand. Keep Connect sharing opt-in. |

## D-pad and text input

[The remote adapter](../apps/tonearm-app/src/tvRemote.ts) handles arrows,
OK, sliders, focus restoration and native input. Use buttons with stable IDs.
Mark an initial control with `data-tv-default`. For a known neighbour supply
`data-tv-left`, `data-tv-right`, `data-tv-up` or `data-tv-down` containing
its ID, without a leading hash. This skips layout reads for unrelated controls.
Omitting a direction uses spatial navigation. Keep hidden pages unmounted
or inert. Use the existing `[data-tv-focus]` ring. D-pad focus on a text field
is separate from DOM focus so users can pass over it without opening Gboard.

```tsx
import { tvTextField } from "../tvRemote";

<input
  type="search"
  aria-label="Search"
  value={query}
  onChange={(event) => setQuery(event.target.value)}
  {...tvTextField("search", query, setQuery)}
/>
```

The other field names are `address`, `username` and `password`. Use
`type="password"` for the masked field. Done or OK commits the edit and
Cancel keeps the old value. Preserve normal input handling for older WebViews.
The native editor is restricted to the main document on the bundled origin.

## Browse and play

[TV library bridge](../apps/tonearm-app/src/tv/library.ts)

```ts
const library = tvLibrary("server"); // "device" uses negative IDs
const newest = await library.albums("added", 0, 12);
const first = await library.open({ kind: "album", id: albumId });
await tvCollection.play(first.handle, tvCollection.trackIndex(first, row));
```

- `albums(sort, offset, limit, artistId?)`, `artists(offset, limit)` and
  `recent(before?, limit)` default to 12 items. `search(text, limit)` defaults
  to 8 per category. Use the history page's `next` as the next `before`.
  `tvArt(id, "list" | "tile" | "cover")` requests 96, 256 or 768 px. The
  server may round up to a supported thumbnail size. Use lazy image loading
  and reserve large covers for Now Playing. Keep only visible rows mounted.
- `open(collection, offset = 0, limit = 12)` accepts `{ kind: "album", id }`,
  `{ kind: "artist", id }`, `{ kind: "folder" }` for roots,
  `{ kind: "folder", rootId, path }`, `{ kind: "favourites" }`,
  `{ kind: "playlist", id }` or `{ kind: "mix", id }`. Album and artist IDs
  are numbers. Playlist and mix IDs are strings.
- Pass `tvDownloads(session)` to `open` to browse saved tracks. This supplies
  `{ kind: "downloads", account }` to `tv_open`. Rust validates the account and
  pages through the download store even when the ordinary library is set to
  the device. Downloaded tracks keep their positive server IDs. Use
  `setTvOffline(session, value)` to persist a change before switching views.
- Rust keeps **one open collection**. Open on selection, never on hover or
  focus. Use `tvCollection.page(handle, offset, limit)` to page it. The limit
  is at most 32. Folders come first, then tracks directly in this folder.
  Total length is `folderCount + trackCount`. Unavailable playlist tracks
  contribute to `unavailable` and are excluded from playback. Use
  `tvCollection.trackIndex(page, row)` for a row in `page.tracks`.
- `tvCollection.play(handle)` plays the whole collection from the start.
  Passing a second argument starts at that playable index.
  `tvCollection.enqueue(handle, "next" | "end")` inserts the whole collection.
  Playback continues after `tvCollection.close(handle)`. Close when leaving
  the page. A new open, account change or document reload invalidates the old
  handle. Reopen from the stored descriptor and offset when navigating back.
  These detail APIs still fetch the original full response once in Rust.
- Use [makePlaylistApi](../apps/tonearm-app/src/playlists.ts) and
  [makeListeningApi](../apps/tonearm-app/src/listening.ts) with `server.send`
  or `deviceSend` for summaries and edits. For online sources use
  [providerApi](../apps/tonearm-app/src/providers.ts). Play the returned
  `item.track` when present. Hide seeking for `track.provider?.live`.

## Playback contract

[TV player bridge](../apps/tonearm-app/src/tv/player.ts)

- `useTvPlayer()` returns `{ playback, problem }`. While waiting, playback is
  null. A subscription error sets `problem`. Engine errors are in
  `playback.error`. The current and next tracks can be null. The snapshot
  includes `index`, `total`, `revision`, `state`, `output`, `shuffle`, `repeat`,
  `signal` and `skippedOffline`.
- `useTvProgress()` returns `positionMs` and nullable `bufferedMs`. Only the
  small component displaying time needs this hook. The native feed sends
  ordinary progress about once a second and handles seeks and changes
  immediately. It stops while hidden and resubscribes with a fresh snapshot.
  Audio, history, Android media controls and Tonearm Connect run independently.
- For a small selection use `tvPlayer.play(tracks, index)` or
  `tvPlayer.insert(tracks, at)`. Use `tvPlayer.transport("play" | "pause" |
  "previous" | "next" | "stop")`, `tvPlayer.seek(ms)` and
  `tvPlayer.modes({ shuffle, repeat })`. Queue edits use
  `tvPlayer.edit("jump" | "remove" | "move" | "clearUpcoming", index?, to?)`.
  Discard stale queue pages whose revision no longer matches. Null rows keep
  their positions.
- These calls control playback **on the TV**, including a queue loaded by
  another Tonearm Connect controller. Controlling an external receiver uses
  [castBridge.ts](../apps/tonearm-app/src/castBridge.ts) and its receiver
  snapshot. Local collection playback rejects an active cast target.
- The seven native calls are `tv_watch`, `tv_unwatch`, `tv_queue`, `tv_open`,
  `tv_page`, `tv_play` and `tv_close`. The typed wrappers handle the channel
  and handle IDs. The first TV subscription replaces the legacy `player`
  feed for this document. Avoid also mounting `usePlayer` or requesting the
  full `android_player_snapshot`.

See the [hardware checklist](testing/manual-checklist.md#android-tv-interface)
for the remaining Google TV Streamer checks.
