# Playlists

Playlists exist in two kinds, matching the library picker:

- **Server playlists** are stored on the server for one user, so every app signed in as that user
  sees them. They hold server tracks only.
- **Device playlists** are kept by the app on one device and hold music from This device. They
  work without a server.

A playlist never mixes the two. Tracks from the other library (for example, from a mixed queue)
are left out, and the notice says how many.

The desktop and mobile apps use the same playlist interface and request bodies for both libraries.

## UI

### Where playlists live

- **Desktop:** a Playlists item in the sidebar under Now playing. Under it, the 8 most recently
  changed playlists, each with a small cover; one click opens the playlist.
- **Phones:** the tab bar is Library · Playlists · Output · Settings. Diagnostics moved into
  Settings as an Open diagnostics row, and the server account and Disconnect moved there too.
- The Playlists screen has the same Server / This device picker as the library. Changing it
  stays on Playlists.

### Screens

- **Playlists:** a grid of cards with New playlist as the primary action. A cover is a 2×2 mosaic
  of the first four distinct album covers, or one generated cover when there are fewer than four.
  A card shows the name, track count and length, and the downloaded mark when downloaded.
- **Playlist page:** laid out like the album page. The header has the cover, name, description,
  count and length, then Play, Shuffle, Download (server playlists only) and the ⋯ menu.
- **Tracks:** each track can be reordered by dragging its handle or with the arrow keys, removed
  with ×, and played by selecting the row.
- **Unavailable tracks:** a track that's no longer in the library shows as "Unavailable track". It
  is skipped by Play and can be removed.

### Adding

- The item menu of tracks, albums, artists and folders has **Add to playlist…**. It opens a picker:
  a dialog on desktop, a sheet on phones. The picker has New playlist… first, then playlists by last
  change.
- Tracks already in the playlist are skipped, and the notice says so: "Added 9 tracks to Road trip
  · 3 were already there".
- **Save as playlist** in the queue asks for a name and saves the whole queue.
- **New playlist** asks for a name (required) and an optional description.

### Playlist menu

The ⋯ menu on a card or the page has:

- Play, Shuffle, Play next and Add to queue.
- Edit name and description…, and Delete playlist…, which asks first.
- Download for server playlists, and Info.

### Offline

- Server playlists are shown read-only from a copy the app keeps. The copy holds the list and every
  playlist that was opened, and it lives in the webview's local storage per account.
- Tracks that aren't downloaded are dimmed with "Not downloaded" and are skipped by Play.
- New, edit, delete, reorder and remove are disabled with the hint "Needs the server". This avoids
  merging edits made offline on two devices.

### Downloads

- A downloaded playlist is a download entry with kind `playlist` and key `playlist:<id>`. Tracks are
  stored once, so tracks an album download already saved aren't downloaded again.
- When tracks are added to a downloaded playlist, the app sends `add` again with the full track
  list, and a notice says "Downloading 3 tracks added to Road trip".
- Deleting a playlist removes its download.

## Server API

All paths are under `/api/v1`, need a signed-in user, and use the usual error body
`{"error":{"message":"…"}}`. A playlist of another user answers 404.

### Types

```ts
PlaylistSummary {
  id: string;            // opaque, URL-safe
  name: string;          // 1–200 characters after trimming
  description: string;   // 0–1000 characters
  trackCount: number;    // entries, including unavailable ones
  durationMs: number;    // sum over available tracks
  artworkIds: number[];  // first four distinct album artwork IDs, in entry order
  updatedAt: number;     // ms since epoch; any change, including reorder
}
Playlist extends PlaylistSummary {
  entries: { entryId: string; trackId: number; track: Track | null }[];  // in order
}
```

- `track` is the same `Track` object the library endpoints return. It is `null` when the track is
  no longer in the library.
- `entryId` is stable for the life of the entry.

### Endpoints

| Request | Body | Answer |
| --- | --- | --- |
| `GET playlists` | — | `PlaylistSummary[]`, newest `updatedAt` first |
| `GET playlists/{id}` | — | `Playlist` |
| `POST playlists` | `{name, description, trackIds}` | `Playlist` (201) |
| `PATCH playlists/{id}` | `{name?, description?}` | `Playlist` |
| `POST playlists/{id}/tracks` | `{trackIds}` | `{playlist, added, skipped}` |
| `POST playlists/{id}/tracks/remove` | `{entryIds}` | `Playlist` |
| `PUT playlists/{id}/order` | `{entryIds, expectedUpdatedAt?}` (every entry once) | `Playlist` |
| `DELETE playlists/{id}` | — | 204 |

Rules:

- A track is in a playlist at most once. On add and create, duplicates are skipped: ones already
  present and repeats within the request. `skipped` counts both, and appends keep the request's
  order.
- `trackIds` that don't exist answer 422 "Some of these tracks are no longer in the library."
  Device IDs (negative) are refused the same way.
- `order` must list exactly the current entry IDs. Otherwise it answers 409 "This playlist changed
  on another device. Open it again to see the changes." The app then reverts its optimistic move
  and shows the message.
- Both apps send the `updatedAt` from the displayed playlist as `expectedUpdatedAt`. The server
  checks it in the write transaction, so concurrent moves of the same entries also return 409
  to the second writer. A request supplying only `entryIds` checks membership and duplicates.
- Signed-in users can manage their own playlists. Scoped API tokens need `read` to browse and
  both `read` and `stream` to edit.
- Unknown `entryIds` in remove are ignored.
- At most 10,000 entries per playlist. Beyond that the request answers 422 and says so.
- Removing a user deletes their playlists.

### Schema

A suggested migration, `…_playlists.sql`:

```sql
CREATE TABLE playlists (
    id          TEXT PRIMARY KEY NOT NULL,
    user_id     INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE INDEX playlists_user ON playlists (user_id, updated_at DESC);

CREATE TABLE playlist_entries (
    id          TEXT PRIMARY KEY NOT NULL,
    playlist_id TEXT NOT NULL REFERENCES playlists (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    -- NULL once the track leaves the library; the entry stays as "Unavailable".
    track_id    INTEGER REFERENCES tracks (id) ON DELETE SET NULL,
    last_track_id INTEGER NOT NULL,
    -- Kept so a track that comes back at the same place is linked again on rescan.
    file_path   TEXT NOT NULL,
    start_ms    INTEGER NOT NULL DEFAULT 0,
    added_at    INTEGER NOT NULL,
    UNIQUE (playlist_id, track_id)
);
CREATE INDEX playlist_entries_order ON playlist_entries (playlist_id, position);
```

Why `file_path` and `start_ms`:

- The scanner keeps a track's ID while its file stays in place. It deletes the track when the file
  disappears, so a moved file comes back with a new ID.
- After a scan, entries with `track_id IS NULL` can be re-linked by `(file_path, start_ms)`.
  `start_ms` tells CUE tracks in one file apart.
- While a track is unavailable, the response uses `last_track_id` for `trackId` and returns
  `null` for `track`. Re-linking updates both IDs and preserves `entryId`.

Positions can be renumbered on every reorder. Playlists are small enough that rewriting them in
one transaction is fine.

### Tests

- Create, add with duplicates (`added` and `skipped`), remove, reorder, and the 409 on a stale
  order.
- Rename and description limits, and 404 for another user's playlist.
- A track deleted by a rescan shows as `track: null`, and is linked again when the file returns.
- `artworkIds` and `durationMs` after these changes.

## App native side (Tauri)

### `api_send`

```rust
#[tauri::command]
async fn api_send(app, method: String, path: String, body: Option<serde_json::Value>)
    -> Result<serde_json::Value, String>
```

- It works like `api_get`: same session, base URL, certificate setting and error strings.
- Failures to connect must start with "Can't reach the server", as `api_get`'s do, so the
  connection monitor switches to offline.
- Methods are `GET`, `POST`, `PATCH`, `PUT` and `DELETE`, with `body` sent as JSON. A 204 answers
  `null`.
- Allow-list the path prefixes it accepts (at first only `playlists`), so the webview can't send
  arbitrary writes.

### `local_send`

```rust
#[tauri::command]
async fn local_send(app, method: String, path: String, body: Option<serde_json::Value>)
    -> Result<serde_json::Value, String>
```

- Device playlists use the same paths, bodies and answers as the server API above. They're stored
  next to the device index, in the same database `local_get` reads.
- Entries hold device track IDs, which are negative. An entry's `track` becomes `null` when its
  folder is removed or the file disappears. Like the server, keep the file path so a rescan can link
  it again.
- Refuse positive (server) track IDs with the 422 message.
- Device playlists aren't tied to an account. They stay when the server is disconnected.

### Downloads store change

- For keys that start with `playlist:`, `add` on an existing entry replaces the entry's
  track list:
  - New tracks are queued, and the entry goes back to `waiting` if it was `done`.
  - Tracks no longer in the list are freed unless another entry holds them.
  - The storage limit is checked only against the new tracks.
- `downloads_tracks` returns the saved tracks in the order given to `add`.

### Optional later

- Move the offline copy of server playlists from webview storage to the native side, if large
  playlists come close to the storage quota (about 5 MB per origin).
- Import and export M3U, sharing playlists with other users, and smart playlists are out of scope
  for now.

## Manual checks

See the "Playlists" section of `docs/testing/manual-checklist.md`.
