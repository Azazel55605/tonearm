# Phase 27 · Signed-in browser player

The headless browser client is in
[`ui/packages/admin/src/player`](../ui/packages/admin/src/player/) and its
screens are in [`ui`](../ui/packages/admin/src/player/ui/). The web package
builds a second HTML entry, and the server and Vite both handle direct visits
to paths under `/player/`. The existing Docker build includes both bundles.

Keep `/` for administration, `/kiosk` for a paired Sendspin player and
`/listen` for guest links. The new tab plays locally and can control
authorized outputs. Other devices on the same account can also control
this tab through Tonearm Connect. For a permanently paired browser use
the [kiosk](sendspin.md#pair-a-browser).

## Screens

[`main.tsx`](../ui/packages/admin/src/player/main.tsx) keeps the session store
at module scope, imports the design styles and initializes materials. Avoid
mounting the admin app, sharing its session checks or importing native Tauri
code. Albums open at `/player`. Other pages use `/player/artists`,
`/player/tracks`, `/player/folders`, `/player/playlists` and `/player/search?q=`.
Detail pages append the ID to `/player/albums/`, `/player/artists/` or
`/player/playlists/`.

| Where | UI work | Existing integration |
| --- | --- | --- |
| Entry | Sign-in, checking, retry, expired session and sign-out | [`session.ts`](../ui/packages/admin/src/player/session.ts) |
| Library | Albums, artists, tracks, folders, artwork and search results | [`client.ts`](../ui/packages/admin/src/player/client.ts) · `player.api.library` and `player.api.art` |
| Playlists | Create, edit, play, add, remove, reorder, delete and manage members | `player.api.playlists` |
| Persistent player | Current item, transport, progress, volume, queue and lyrics | [`index.ts`](../ui/packages/admin/src/player/index.ts) · `player.load`, `insert` and `command` |
| This tab | Allow control, rename this tab and show connection status | [`connect.ts`](../ui/packages/admin/src/player/connect.ts) · `player.connect` |
| Outputs | This browser, authorized players, groups and saved receivers | `player.api.outputs.list()`, `player.selectOutput(target)` and [`remote.ts`](../ui/packages/admin/src/player/remote.ts) |
| Now playing | Browser quality, capabilities and Signal Path | [`local.ts`](../ui/packages/admin/src/player/local.ts) and [`capabilities.ts`](../ui/packages/admin/src/player/capabilities.ts) |

On a phone keep transport visible as a mini player. Open the full queue,
output picker and Signal Path from Now playing. On a wider screen the same
state can drive a persistent bottom bar and side panel. Keep the player alive
during navigation. Use client-side navigation for internal links. A full
reload keeps the login and discards the tab's in-memory queue.

## Session and data flow

`main.tsx` already calls `session.restore()` and subscribes using
`useSyncExternalStore`. Render by `view.status`.

- `checking` shows pending state.
- `signedOut` shows username and password. Submit with
  `await session.login(username, password)`. Disable repeat submissions while
  pending. Show a short notice when `view.expired` is true.
- `unavailable` shows `view.error` and a retry calling `session.restore()`.
- `ready` provides `view.player`. Display `player.api.session.user` and
  sign out with `await session.logout()`. Key the signed-in subtree and
  any request caches by `player.api.session.context`. Clear them on sign-out.

In the signed-in subtree, subscribe to both stores unconditionally.

```tsx
import { useSyncExternalStore } from "react";
import type { BrowserPlayer } from "./index";

function usePlayback(player: BrowserPlayer) {
  const local = useSyncExternalStore(player.local.subscribe, player.local.getSnapshot);
  const remote = useSyncExternalStore(player.remote.subscribe, player.remote.getSnapshot);
  const playback = remote.target ? remote.snapshot : local;
  return { local, remote, playback };
}
```

A selected remote can temporarily have no snapshot. Show its loading or error
state and disable transport. Never display the paused local queue as that remote.
The local queue contains tracks. The remote queue contains IDs.

## Library and search

All examples below use `const { library, playlists, outputs } = player.api`.
The typed client handles URL encoding, session checks and errors.

- `library.stats()` returns counts. `albums({ offset, limit, sort, artistId })`,
  `artists({ offset, limit })` and `tracks({ offset, limit })` return
  `{ items, total, offset, limit }`. Default page size is 100, maximum 500.
  Album sort accepts `title`, `artist`, `year` or `added`.
- `library.album(id)` includes ordered tracks. `artist(id)` includes albums.
  `artistTracks(id)`, `track(id)` and `lyrics(id)` supply playback and details.
  A lyrics 404 means no lyrics. Sidecar files can exist even when
  `hasLyrics` is false. Try the request on opening Lyrics.
- `library.folders()` lists roots. Pass `folders(rootId, path)` for a folder.
  Use `folderTracks(rootId, path, offset)` for Play folder. Follow the
  configured recursion and order, paging by 5,000 until a shorter page.
- `library.search(text, limit)` returns `{ artists, albums, tracks }`, by
  default 20 of each. Ignore stale results when the search term changes.
- Use `player.api.art(track.artworkId, 256)` or
  `player.api.art(album.artwork?.id, 512)`. Missing IDs return `undefined`.
  Ignore the general API's artwork and stream URLs. The player supplies its
  own scoped URLs for images and audio.

## Playlists

- `playlists.list()` returns summaries including `role`, `ownerName`,
  `memberCount` and `updatedAt`. `get(id)` returns entries in order.
  Keep a row for each unavailable track (`entry.track === null`).
  Use `entryId` for reordering and removal, and filter unavailable entries
  before computing the selected playback index.
- `create(name, description, trackIds)` returns the new playlist.
  `edit(playlist, { name, description })`, `remove(playlist, entryIds)`
  and `reorder(playlist, allEntryIdsInOrder)` return the updated playlist.
  `add(playlist, trackIds)` returns `{ playlist, added, skipped }`.
  Use the returned version for the next edit. On HTTP 409 reload and
  explain that another controller changed the playlist.
- Viewers can play. Editors can also edit. Owners can `delete(id)`,
  `members(id)`, `share(id, username, "viewer" | "editor")` and
  `unshare(id, userId)`. Sharing uses an exact username.

## Playback and queue

Call these from gestures. Fetch track lists before enabling Play when
possible. Some browsers require a fresh click after an asynchronous fetch.

```ts
await player.load(tracks, index);
await player.insert(tracks, true); // true plays next, false appends
await player.command({ type: "pause" });
await player.command({ type: "seek", positionMs: 12500 });
await player.command({ type: "volume", level: 65 });
```

Other command types are `play`, `stop`, `previous`, `next`, `clearUpcoming`,
`jump` or `remove` with `index`, `move` with `from` and `to`, `mute` with
`muted`, `shuffle` with `enabled`, and `repeat` with `mode` equal to `off`,
`all` or `one`. Indices start at zero. Volume is 0–100. Positions are
track-relative milliseconds, including for CUE tracks. The engine handles
file offsets, fallback, queue progression and repeat.

Show `local.loading` as buffering. For `local.needsGesture`, offer a
Play button calling `player.command({ type: "play" })`. Display
`local.error` with Retry and Skip. Hide the volume slider if
`player.local.capabilities.volume` is false. The operating system controls
the level there. Local playback reports to admin Now streaming every ten
seconds and on playback changes. Admin pause and stop are honored.
Local reports are transient and do not write listening history.

## This tab as a Connect target

Put **Allow control from my devices** and **Player name** under This browser
in the output picker. The session store enables same-account control when
the user signs in. Each tab has its own ID and a default name such as
**Browser 48BE**. Changes apply to the current tab. No pairing code is needed.

```tsx
const tab = useSyncExternalStore(player.connect.subscribe, player.connect.getSnapshot);
```

- Bind `tab.enabled` to `player.connect.setEnabled(enabled)`. On save,
  call `player.connect.setName(name)` with 1–64 characters. Use `tab.name`
  for the browser label. A caller constructing `createPlayer` outside
  the session store must enable the tab explicitly.
- `tab.status` is `off`, `connecting`, `online`, `retrying` or `suspended`.
  Show `tab.error` when present. Selecting another output suspends incoming
  control so commands never pass from one receiver to another. Selecting
  This browser again resumes it. Closing the page withdraws it, with a
  12-second server expiry if the browser disappears without notice.
- Incoming controls use the same local queue and Signal Path as screen
  controls. Keep the **Press Play to allow audio** action visible when
  `local.needsGesture` is true. When a handoff requires a tap, the original
  player continues. A successful playing handoff waits for a real browser
  playing event. Paused transfers keep the queue, position and pause state.
- A tab accepts server-library queues, transport, seek, queue edits, repeat,
  shuffle and supported volume controls. Browser targets have no native DSP,
  hardware selection, timed room synchronization or radio continuation.
  The desktop and phone apps use their existing Connect picker. Rebuild
  them for the browser fader and the browser-specific control restrictions.

## Outputs

1. Show **This browser** with `player.selectOutput(null)`. Refresh
   `outputs.list()` on opening the picker. Use `{ kind: "connect", id }`
   for `players`, including other tabs and Sendspin groups. The client
   removes the current tab. Use `{ kind: "receiver", id }`
   for `receivers`. Display the receiver's status and whether it is active.
2. `await player.selectOutput(target)` pauses local playback and observes
   the existing remote queue. Selecting an output never replaces its queue.
   Use `player.load` for an explicit Play action. Pass **Pause history** as the
   optional third argument to both `player.load` and `player.insert` for
   receivers and Sendspin groups. Adding music to an empty queue starts a
   new session. Existing queues retain their history setting. Native players
   use their own settings and browser tabs do not record history.
   Leaving a remote or signing out does not send Stop. Returning to the
   browser leaves local playback paused.
3. `remote.snapshot` follows the target every 1.5 seconds, backing off on
   errors. Hydrate only the visible IDs via `outputs.tracks(ids)` in batches
   of up to 200. Map by ID to preserve queue order and duplicates. Keep
   inaccessible entries unavailable. Respect nullable volume and optional
   mute. Native Connect players keep their own volume policy.
4. Disable controls while `remote.busy`. Show `remote.error` or
   `remote.snapshot.error`. Catch rejected commands. HTTP 409 refreshes the
   snapshot automatically. Show the server's reason, which can include a
   changed queue or a browser waiting for a Play gesture. Leave it to the
   user to retry. `player.remote.refresh()` retries observation.

## Signal Path and quality

- Pass `local.signalPath` to the shared Signal Path view. For a remote
  use its own `snapshot.connect?.signalPath` when available. Leave missing
  hardware information unknown. Never show the browser's path for a receiver.
- `player.local.capabilities` exposes browser codec probes, adjustable
  volume, Media Session API availability and server encoder support.
  `player.local.setQuality("auto" | "original" | "mp3")` changes the local
  preference. Show MP3 only if `server.mp3` and `codecs.MP3` are both truthy.
  `local.format` identifies the selected representation.
- Automatic prefers the original when advertised. It can retry FLAC, then
  320 kbps stereo MP3 at 48 kHz on a decoder failure. If no compatible
  encoder is available it can still try the original. Explicit quality
  stays fixed. Converting a lossy source to FLAC cannot restore lost detail.
  Only original transport can report bit-perfect bytes. Browser mixing,
  resampling, hardware channels and the DAC remain unverified.

## Server contract

The first-party adapter lives under `/api/v1/player`. The
[route table](../crates/tonearm-server/src/api/player/mod.rs) and
[typed calls](../ui/packages/admin/src/player/client.ts) define this contract.
The existing public API and kiosk protocol keep their own authentication.

- `POST /login` uses normal Tonearm credentials and login throttling.
  `GET /session` restores the session. `POST /logout` revokes it.
  The player cookie is HttpOnly, SameSite Strict, scoped to the adapter and
  marked Secure for HTTPS browser sign-in. Serve the player and API on
  the same origin. Use HTTPS at the reverse proxy.
- The client sends `X-Tonearm-Player` automatically. A public context ID
  binds requests to the intended session. Image and audio URLs carry
  that ID in the query because HTML media elements cannot set the header.
  The cookie is required even with the ID. Keep credentials out of web
  storage. A 401 clears the tab. `PlayerError` exposes status, code and
  message. Handle network failures separately.
- The tab controller long-polls `POST /connect/tabs/{tab}` with changed
  snapshots, position and command acknowledgments. `DELETE` withdraws it.
  The server derives the target ID from the session and tab, forces
  same-account visibility and removes that login's tabs on logout.
- `GET /tracks/{id}/audio?format=original|flac|mp3&context=…` serves
  library files with byte ranges. FFmpeg prepares the full converted file
  before serving it, so the first request can take longer. The server
  reuses up to eight temporary renditions and limits conversion concurrency.
  Original audio works without FFmpeg. External provider playback, offline
  downloads and native DSP aren't part of this browser adapter.

Run `pnpm --filter @tonearm/admin dev` with the server running and open
`/player`. Set `TONEARM_SERVER` to point Vite at a different server.
Use the [manual checklist](testing/manual-checklist.md#browser-player) for
real output and browser testing.
