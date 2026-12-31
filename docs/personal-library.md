# Personal library tools

Phase 25 adds the server and device catalogue operations, native playback
and file commands, and a [typed app client](../apps/tonearm-app/src/personal.ts).
The desktop and phone screens use these commands. The separate
[active music card scan](music-cards.md) uses the Library button and NFC
flow. Physical device checks are still open.

## Connecting a screen

```ts
import { personal, chapters, passage, playlistFiles } from "./personal";
const api = personal(scope); // "server" or "device"
```

Use the library of the item, which can differ from the open tab during
playback. Keep device IDs negative. Discard stale replies on account, scope
and item changes. Server data needs a connection, even for downloaded tracks.
Device data stays in the device catalogue. Neither writes tags to audio files.
Use the normal error notice and refetch after a mutation. Dates, version
numbers and playback positions are in milliseconds. Use opaque IDs as supplied.

The client sends a tagged action such as
`{type:"search",query:"genre:jazz year:1970-1980"}` to
`POST /api/v1/personal` via `api_send`, or to the same `personal` path
via `local_send`. See [the full action list](../crates/tonearm-listening/src/personal/mod.rs).
All operations require read access. Writes also require stream access. A
successful write without a response body returns `null`. No new admin page
or background task on the server is required. Upgrade both app and server
and run an incremental scan to index existing lyric sidecars.

## Playlists

- In the playlist list, combine `usePlaylists(scope)` with `api.folders()`.
  Each private folder has `{id,name,playlists}`, where playlists are IDs.
  Unfiled lists have no assignment. Use `saveFolder(name, id?)` to create
  or rename, `movePlaylist(playlistId, folderId | null)` to move or unfile
  and `deleteFolder(id)` to unfile everything inside. The one-level folders
  are independent for each user, including on shared playlists.
- Open **Version history** from the playlist menu. Call `api.history(id, before?)`
  and pass `next` back as `before` until null. Pages hold 50 versions.
  Display `version` as a date, plus author, operation and track count.
  A migrated `baseline` has no known author. Use `api.version(id, version)`
  for a preview. Compare entry IDs with the current detail for additions,
  removals and order. Render null `trackId` as **Unavailable** and show saved
  title and artist when present.
- Only show **Restore** when `canRestore` is true. Confirm with
  `api.restore(id, preview)`. It uses the preview's `updatedAt`. On conflict,
  reload both current details and preview and ask again. A restore adds
  a revision with that name, description and ordered entries. If the
  preview and playlist detail refer to different revisions, **Refresh
  comparison** reloads both before enabling Restore. Sharing,
  personal folders and tags stay as they are. Deleting a playlist removes
  its versions. The existing playlist store sends the last known revision
  for edits when a detail is loaded.
- After restore or import, call `store.refresh(scope)` and
  `store.load(scope, id)` on the existing `usePlaylistStore()` instance.
  Use the ID of the new playlist after import.

### Playlist file workflow

1. Choose **Import playlist…** next to creation. Use `playlistFiles.openAndroid()`
   for the system picker or `playlistFiles.read(file)` from a desktop file
   input accepting `.m3u,.m3u8,.xspf`. A cancelled Android picker returns null.
   Limit input to 1.5 MB and 10,000 entries. M3U supports Windows-1252 fallback.
2. Call `api.review(format, text)` and show ordered rows. This step only
   compares paths against the selected catalogue. It never opens a listed
   path or URL. Matched rows are checked by default. Duplicates are skipped
   by default. For missing or ambiguous rows require a track selection or
   explicit **Skip**. Show candidate IDs as track choices using the library's
   normal detail loader. Offer search for alternate matches, including when
   `more` is true. Show the final unique count with `reviewedIds(review, choices)`
   after resolving all rows.
3. Call `api.importPlaylist(name, review, choices)` once on confirmation.
   Use a `Map<number, number | null>` keyed by **zero-based row index**.
   A number is the chosen track ID and null skips the row. This creates a
   normal playlist through the existing playlist API.
4. Choose **Export…** from the playlist menu. Choose `"m3u" | "m3u8" | "xspf"` and
   call `api.exportPlaylist(id, format)`. Show `skipped` for unavailable
   entries and confirm `playlistFiles.save(format, result)`. Desktop returns
   a new path in Downloads. Android opens Save As and returns the saved name
   or null on cancel. Exports use library-relative paths. Tonearm preserves
   CUE offsets in its own extension fields, which other players may ignore.

## Now Playing

Use the track menu for **Bookmarks and chapters** and the waveform for the
two loop markers. Keep two actions visible on phones, **Set A** then **Set B**,
with **Clear** available as soon as the first marker is set. They are hidden
until **Show A–B loop** is on in Settings → Playback.

| Interaction | Call and behavior |
| --- | --- |
| List and jump | Load `api.bookmarks(track.id)` and `chapters(track.id)` separately. Use the existing seek action with `positionMs`. Hide the chapter list if empty. |
| Save or edit | `api.saveBookmark(track.id, positionMs, name, bookmarkId?)` returns the saved bookmark. Use `api.deleteBookmark(id)` to remove it. Bookmark positions are relative to the track, including CUE cuts. |
| Read loop | Subscribe with `passage.listen(receive)` and initialize from `passage.get()`. Unsubscribe on unmount. The payload is null or `{id,a,b}`. Compare `id` with `String(track.id)`. |
| Set loop | Keep a draft A locally. Send `passage.set(track.id, [a, b])` once both points are set. Require `0 <= a < b <= durationMs` and at least 100 ms. Follow the event for confirmed state and surface normal player errors. |
| Clear | Call `passage.set(track.id, null)`. Drop drafts on track or output changes. Stop, a different track and seeking outside the loop clear the active range. |

The engine starts at A and repeats up to B, excluding B. Crossfade is suspended
during looping. Offer it on seekable native file playback with known length,
including seekable server files, downloads and device tracks. Hide it on remote
outputs, synchronized followers, live streams and generated audio.
Chapter lookup reads the file on demand through `GET tracks/{id}/chapters`
or `local_get`. Supported sources include container chapters reported by
the decoder, ID3 chapters, numbered chapter tags and MP4 `chpl` lists.
Format support depends on what the file exposes.

## Tags, notes and reviews

Reuse one searchable tag sheet for the track, album and playlist menus. Use
`{kind:"track"|"album",id:number}` or `{kind:"playlist",id:string}`.
Show short removable chips and allow the sheet to scroll above the phone
keyboard. Tag, folder and bookmark names take 1 to 120 characters.

- Call `api.tags(item)` for the picker. Each tag has `id`, `name` and
  `on`. Call `api.tagItem(item, id, on)` to set its assignment explicitly.
  For quick creation, use `api.saveTag(name)` and then assign the returned ID.
- **Discover → Tags** uses `api.tags()` and `api.tagged(id)`. The latter returns
  direct track, album and playlist IDs. Search and smart rules also include
  tracks within tagged albums and accessible tagged playlists.
- Use `api.saveTag(name, id)`, `api.mergeTags(from, into)` or
  `api.deleteTag(id)`. Merge updates smart rules in the same transaction.
  A smart rule referencing a tag blocks its deletion. Refresh smart lists
  after a merge.
- **Tag** is in `RULE_FIELDS` in [rules.ts](../ui/packages/design/src/listening/rules.ts).
  [SmartRuleEditor](../ui/packages/design/src/components/SmartRuleEditor.tsx)
  takes choices from `api.tags()` and keeps the selected ID as a string.
  The rule is `{field:"tag",op:"is"|"isNot",value:tag.id}`. The operator
  and validation helpers already accept this field.
- **Track and album details** use `api.notes(item)`. Show the `mine` entry
  in an editor and the other visible entries as signed reviews. Use
  `api.saveNote(item, text, published)` with a 5,000 character limit.
  Each author has one note per item. Default to private, keep the current
  choice for edits, require explicit opt-in to publish on the server and
  pass false to unpublish. Empty text deletes the note. Hide publishing for
  device music. Render all text as plain text.

## Search

Library search has **Everything** for quick navigation and **Tracks and lyrics**
with a compact filter sheet and removable chips. Debounce input, reset the
offset on changes and ignore superseded replies. Call
`api.search(query, offset = 0, limit = 50)` and pass back `next` until null.
Page size is capped at 100. Combine up to 20 terms in 500 characters.
All terms must match. Quote a value containing spaces.

| Query | Match |
| --- | --- |
| `"blue hour"` | Title, artist, album or lyrics |
| `genre:jazz year:1970-1980 codec:flac` | Genre and codec fragments with an inclusive year range |
| `artist:"Some Person" albumArtist:Quartet` | Track and album artist. Other text fields are `title`, `album`, `composer` and `path`. |
| `tag:"Late night"` or `tagId:<id>` | Exact tag name or ID. Use the stable ID for chips. |
| `lyrics:"search phrase"` | Stored lyric fragment, with the first matching parsed line where available |

Each hit is `{track, lyric}`. A non-null lyric includes `line`, a zero-based
`index` and nullable `positionMs`. Show the line as a snippet. Offer **Play
from line** only when the time is non-null and the route can seek. Start the
track, wait for that track to become current and then seek, including time
zero. Changing the controlled player cancels pending jumps to lyric lines,
bookmarks and chapters. Server lookup uses embedded text, indexed LRC sidecars and already
cached lyrics in that order. Searches make no external requests.

## Discover and Settings

- **Discover → New music** uses `api.inbox(before?)`. Show the total `unread`
  track count as a badge. The newest page contains up to 30 fifteen-minute
  groups. Use each group's `addedAt`, `trackCount` and `unread` and pass
  `next` as the older page cursor. Expand with `api.inboxTracks(group, offset)`
  in pages of 100. Use its own `next`. Refresh on foreground and scan completion.
- **Mark read** uses `api.markRead(group.last)` and covers that group and
  all older arrivals. Use the newest group's last ID for **Mark all read**.
  Read state follows the account. A restored file at the same path and
  CUE offset reattaches to its original arrival. Migration does not mark
  the existing collection as new.
- **Settings → Library updates** lists `inbox.sources`. Call
  `api.setSources(null)` for all roots including future ones, an array of
  root IDs for selected folders, or `[]` for none. This controls the inbox
  and alerts for newly indexed library tracks. Provider catalogues and
  playlist edits are outside this feed.
- **System notifications** are separately opt-in per installation and
  account or device library. Read `api.alerts()`, call `api.alerts(true)`
  on a deliberate tap and `api.alerts(false)` to disable. Handle Android
  permission denial without hiding the inbox. Windows uses a toast and Linux
  uses `notify-send`. The native worker checks enabled sources once a minute
  while Tonearm is running and batches additions until a stable check or
  about 15 minutes. It starts at the latest addition on enable. There is no
  push service while the app process is stopped.

See the [manual checklist](testing/manual-checklist.md#personal-library-tools)
for device, import and account tests.
