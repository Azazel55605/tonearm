# Local library and offline mode

The desktop and Android apps can play music stored on the device and keep
working when the server can't be reached. Two pieces:

1. **Offline mode.** With a saved server that doesn't answer, the app opens
   straight into a library of downloaded content, retries in the background
   and switches back when the server returns.
2. **This device.** A second library built from folders the user picks,
   indexed by the app itself.

## Library sources

The Library header gets a segmented source picker: **Server · This device**.
On desktop it sits next to the title; on phones, under it.

- Both sources use the same screens: Albums, Artists, Folders, search, the
  item menu, marks.
- The last used source is remembered per server account and opened on start.
- Without a saved server only This device exists and the picker is hidden.
- The queue can hold tracks from both sources. Each queue entry records its
  source, so the player knows how to open it.

### Data source interface

Screens read the library through one interface with three implementations:

| Source | Reads from |
| --- | --- |
| Server, online | the server API (today's `library` in `bridge.ts`) |
| Server, offline | stored download tracks (`downloads_tracks`), grouped in the app |
| This device | `local_*` Tauri commands backed by the device index |

Every implementation returns the existing `Album`, `Artist`, `Track` and
`Page` types, so screens don't branch on the source. Track and album IDs are
only unique within a source; the source is part of every key the UI builds
(cache keys, download keys, React keys).

## Offline mode

### Start-up

If a server was used before, the app no longer waits for it.

1. It opens the library at once and checks the server in the background
   (`server_check`, about 4 s timeout).
2. Server answers: nothing visible happens.
3. No answer: the Server source switches to offline. It shows downloaded
   content only, in the same screens:
   - Albums and Artists are grouped from the stored tracks' details.
   - Folders lists the folders that were downloaded, as entries; stored
     tracks don't carry their server path.
   - Search covers downloaded tracks.
   - "Shuffle library" becomes "Shuffle downloads".
4. The server answers but refuses the session: this is not offline. The app
   shows "Sign in again" and doesn't retry.

### Connection status

Status always has a text label. It uses neutral text colours, not the Signal
Path status colours.

- **Desktop:** the sidebar footer (today "admin · localhost:8351") reads
  "Offline · showing downloads", with "Trying again in 20 s" under it and a
  **Try now** button.
- **Phone:** an **Offline** pill in the Library header. It opens a sheet:
  "Can't reach localhost:8351", when it was last reached, **Try now**,
  **Server settings**, **Disconnect**.
- While a check runs, "Checking…" replaces the countdown and Try now is
  disabled.

### Retrying

- After 5 s, 15 s, 30 s, then every minute.
- Also at once when the app returns to the foreground, the network changes,
  or the user presses Try now.
- When the server answers: a short "Back online" notice and the Server source
  swaps to the full library. The current screen stays where it is; an album
  page shows all its tracks again.

### Playback during an outage

- The playing track continues as far as it has buffered.
- Queue tracks that are downloaded play from the device; the rest are
  skipped with one notice: "Skipped 3 tracks that aren't downloaded".
- Items that need the server are disabled with the hint "Needs the server":
  Download, Show in folder for server folders, and receivers hosted by the
  server.

### Offline artwork

Downloads already save `cover-{id}.jpg`. The `art` protocol handler serves
the saved cover when one exists and only asks the server otherwise, so covers
also load offline and without a round trip online.

## This device

### Without a server

The Connect screen gets a second action, **Use without a server**. It opens
the This device library; a server can be connected later from Settings.

### Choosing folders

The user picks folders; the app doesn't scan a fixed Music folder, which
would miss music stored elsewhere.

Settings gets a section **Music on this device**:

- A list of folders, each with its track count and when it was last scanned.
- **Add folder**: the system folder picker. On desktop a native dialog; on
  Android the Storage Access Framework picker, whose permission is kept
  across restarts.
- **Scan again** and **Remove** per folder. Removing a folder removes it from
  the index, never the files.

An empty device library shows "Add a folder with music" with an **Add
folder** button. While scanning, a line under the Library header reads
"Scanning… 1,204 tracks"; new items appear as they're found.

### Index

- Built in the app with `tonearm-library` (walk, tags, CUE, artwork), the
  same code the server uses.
- Stored in SQLite in the app data directory. The plan decides how much of
  the server's schema and queries can be shared.
- Rescans are incremental, like the server's (`scan::diff`). Desktop also
  rescans when the app starts; a folder watcher is not part of this round.
- Local artwork is served through the `art` protocol under its own path
  prefix, so it never collides with server artwork IDs.

### Android storage

The system picker grants a tree URI, not a file path. Walking and reading
go through the Kotlin bridge (DocumentFile and file descriptors), and the
engine needs a track source that reads from a descriptor as well as from a
path. This must be proven on a device before the Android part is claimed to
work; it goes into the manual checklist.

### Item menu for local items

- Play, Play next, Add to queue, Shuffle, Go to album/artist, Info as today.
- Download is left out.
- Show in folder opens the This device Folders view.
- Info shows the file's location.

### Signal Path

The transport stage reads "Local file". Decoder and output stages are
unchanged.

## Casting local files

Local and downloaded tracks cast through the app's own relay, like
downloaded tracks today: the relay serves the file to the receiver on the
LAN. Receivers hosted by the server can't reach device files; casting a
local track to one is disabled with the hint "Choose a receiver on this
network".

## Native contract

The interface is built against these Tauri commands and events; the
TypeScript side is in `apps/tonearm-app/src/device.ts` and `bridge.ts`.

- `local_state` returns the picked folders (`id`, `name`, `location`,
  `trackCount`, `scannedAt`, `scanning`) and `scan: { found }` while a scan
  runs.
- `local_action({ action })` takes `addFolder` (opens the system picker and
  resolves when it closes), `removeFolder { id }` and `rescan { id }`.
- Event `local-library-changed` whenever folders or scan progress change.
- `local_get({ path })` answers the server's library API paths (`albums?…`,
  `albums/{id}`, `artists…`, `library/folders?…`, `tracks/random…`,
  `search?q=…`, `tracks/{id}/lyrics`, `tracks/{id}/folder`) from the device
  index, with the same JSON shapes.
- **Every device ID is negative**: tracks, albums, artists, artwork and
  folder roots. Server IDs are positive, so caches, queue entries, download
  marks and `art:` URLs never collide. `player_load` and the cast relay open
  a negative track ID from the device index; the `art` handler serves a
  negative artwork ID from the device's artwork.
- Until these commands exist, the app shows "Music on this device isn't
  available yet" in the device library and in Settings.

Offline mode needs no new commands. Reachability is checked with
`api_get("auth/me")`: "Can't reach the server…" means offline, "Sign in to
the server again." means signed out, and any other answer means online.

## Testing

- Unit: the offline grouping of stored tracks into albums and artists, the
  retry schedule, source-aware keys, queue skipping of tracks that aren't
  downloaded.
- UI: the source picker, the offline footer and sheet, Try now, the empty
  device library, the folder list in Settings.
- Rust: device index scan and rescan against fixture folders; the `art`
  handler preferring saved covers; the relay serving a local file.
- Manual checklist: starting with the server down, the server returning
  while browsing, Android folder picking and playback from a picked folder,
  casting a local file.

## Out of scope

- Merging the server and device libraries into one view.
- A folder watcher for the device library.
- Uploading local files to the server.
