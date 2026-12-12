# Favourites, history and mixes

Three features that share one data layer:

- **Favourites:** a heart on tracks, albums and artists.
- **History:** the tracks you played, browsable by day, with stats.
- **Mixes:** ready-made mixes built from the library and your listening, plus your own smart
  playlists built from rules.

They are built in that order: mixes need favourites and history.

## Where the data lives

Like playlists, everything follows the library picker:

- **Server music:** stored on the server for one user, so every app signed in as that user shares
  favourites, history, stats, mixes and smart playlists.
- **This device:** stored by the app in the device catalog, without a server.

Nothing mixes the two. A favourite, play or smart playlist belongs to one library.

## Recording plays

- A play **counts** once the track has played for half its length or 4 minutes, whichever comes
  first. Only time actually played counts: pauses don't, and a seek doesn't add the skipped part.
- A **skip** is a track left (next, previous, another track chosen, stop) before 30 seconds of play
  without having counted. Skips aren't listed in History; they're kept for rules and mixes.
- A track played again (Repeat one, or chosen again) starts a new play.
- Tracks shorter than 30 seconds count once they finish and are never skips.
- Each play keeps the track's title, artist and album as text, so History still reads properly when
  the track leaves the library.

Who records:

- The app records what its own engine plays: server music on the server, device music in the
  device catalog. Direct casting from the app records the same way.
- Server receivers (casting hosted by the server) record on the server, for the user who started
  the queue.
- **Pause history** is a setting per device. While it's on, that device records nothing. A queue
  started on a server receiver from a device with history paused is started with recording off,
  and stays that way until it's replaced.

Offline:

- Plays of server music made while the server can't be reached wait in a small file in the app's
  data folder and are sent as one batch when the server is back, each with its original start time.
  Plays are only ever added, so nothing needs merging.
- At most 5,000 plays wait; beyond that the oldest are dropped.
- Favourites of server music are shown from a saved copy. Hearts and the menu items are disabled
  with the hint "Needs the server", as for playlist edits.
- Mixes and smart playlists of server music need the server. Offline, the You tab shows them dimmed
  with "Needs the server"; History shows the last copy it loaded.

## UI

### The You tab (phones)

The tab bar becomes **Library · You · Output · Settings**. You replaces Playlists; the person icon
marks it. Top to bottom:

1. **Header:** the user's display name and server, or "This device", and the Server / This device
   picker. Selecting the name opens the account section in Settings; the account stays there.
2. **Shortcuts:** three tiles in a row: Favourites (count), History (last played, e.g. "2 h ago")
   and Stats (listening time this week).
3. **Mixes:** a row that scrolls sideways: ready-made mixes, then smart playlists, then a
   New smart playlist card. Empty mixes are hidden.
4. **Playlists:** the playlist grid with New playlist, as before.

### Desktop

The sidebar gets a section headed **You** with Favourites, History, Stats, Mixes and Playlists. The
8 most recent playlists stay under Playlists. Mixes opens a page with every mix and smart playlist;
Playlists keeps its page. Both pages have the library picker.

### Hearts

- A heart button on the album page header, the artist page header, Now playing (desktop player bar
  and phone) and on track rows. Desktop rows show it on hover or focus, and always when it's on.
  Phone rows show it only when it's on.
- The item menu of tracks, albums and artists has **Add to favourites** or **Remove from
  favourites**.
- Hearts are icon buttons with the label "Add to favourites" / "Remove from favourites" and
  `aria-pressed`. On uses the accent as a selected state.
- Changes are optimistic. If the request fails, the heart reverts and a notice gives the error.

### Favourites page

Tabs: **Tracks · Albums · Artists**. Tracks has Play and Shuffle and lists the newest favourite
first. Albums and Artists use the existing grids, newest first. Empty tabs say "No favourite tracks
yet. Select the heart on a track to add it." (and the same for albums and artists).

### History page

- Plays grouped by day: Today, Yesterday, then "Mon 7 Dec" (with the year when it isn't this year).
  Each row shows the time it started. Older days load as you scroll (pages of 100).
- Selecting a row plays that track. The row's ⋯ menu has the usual track items plus **Remove from
  history**. A row whose track left the library shows "Not in the library" and can't be played.
- The page menu has **Clear history…**, which asks: "Clear all listening history? Play counts,
  stats and mixes start again." with Clear history as the danger action.
- While history is paused on this device: "History is paused on this device" with **Resume**.

### Stats page

A Week · Month · Year · All time switch (the last 7, 30 and 365 days). Then the total listening
time and play count, and the top 10 artists, albums and tracks with their play counts. Each item
opens its page or plays.

### Mixes

Ready-made mixes. Each is live and leaves out tracks that you skipped 3 or more times in the last
90 days without a counted play in that time.

| Mix | Tracks | Order | Limit |
| --- | --- | --- | --- |
| On repeat | Counted plays in the last 30 days, at least 2 | Most plays first | 50 |
| Most played | Counted plays ever, at least 3 | Most plays first | 100 |
| Rediscover | At least 5 counted plays, none in the last 90 days | Random | 50 |
| Recently added | Added to the library in the last 60 days | Newest first | 100 |
| Never played | No counted play | Random | 100 |
| Favourites shuffle | Favourite tracks | Random | 200 |
| *Artist* mix | One per favourite artist, up to 8, most played first: that artist's tracks, favourites and most played first | As described | 50 |

- A mix with no tracks is hidden. On repeat and Most played need 5 or more tracks to show.
- "Random" uses a seed that changes once a day, so a mix keeps its order for the day.
- Mix covers are generated covers with a small "Mix" label; smart playlists say "Smart".

### Mix and smart playlist pages

Laid out like a playlist page: cover, name, a one-line description (e.g. "Played a lot, but not in
the last 3 months"), track count and length. Then Play, Shuffle, **Save as playlist** and ⋯
(Play next, Add to queue, Add to playlist…). Tracks can't be reordered or removed. Smart playlists
also have **Edit rules…** and **Delete smart playlist…**, which asks first. Save as playlist asks for
a name, suggesting the mix's name with today's date.

### Smart playlist editor

A dialog on desktop, a full sheet on phones.

- Name (required, 1–200 characters).
- "Match **all** / **any** of these rules", then rule rows: field, operator, value, and remove (×).
  At least 1 and at most 20 rules.
- **Add rule**, then Sort and Limit (Off or 1–10,000 tracks).
- A live line under the rules: "214 tracks · 15 h 2 min", updated a moment after each change.
  Invalid rules show their message under the row, and Save stays disabled until they're fixed.

Fields and operators:

| Field | Operators | Value |
| --- | --- | --- |
| Artist, Album artist, Album, Title, Genre, Composer | is, is not, contains, doesn't contain | text |
| Year | is, is not, before, after, between | year 1000–2999 |
| Codec | is, is not | choice from codecs in the library |
| Sample rate | is, at least, at most | choice of rates in the library |
| Bit depth | is, at least, at most | 16, 24, 32 |
| Lossless | is | Yes / No |
| Favourite | is | Yes / No |
| Play count | is, at least, at most | 0–100,000 |
| Last played | in the last, not in the last | number of days, weeks or months |
| Skips | at least, at most | 0–100,000 (last 90 days) |
| Date added | in the last, not in the last | number of days, weeks or months |

Text comparison ignores case. "Last played is not in the last …" includes tracks never played.

Sort: Random (daily seed), Most played, Least played, Recently played, Recently added, Title,
Artist, Album, Year.

Messages:

- "Enter a name for this smart playlist."
- "Enter a year between 1000 and 2999."
- "Enter a number between 0 and 100,000."
- "Enter some text to match."
- "A smart playlist can have at most 20 rules."

### Settings

Settings → Playback gets **Pause history** with the hint "Stops recording plays on this device.
History, stats and mixes keep what they have."

## Architecture

### `tonearm-listening` crate

A new crate next to `tonearm-playlists`, using sqlx on SQLite, with the same code for the server
(per user) and the device catalog (one user). Each index supplies a `listening_tracks` view with the
columns the crate needs.

- `favourites`: add, remove, list per kind (newest first), and check a batch of ids.
- `plays`: record a batch, list by day with paging, remove one, clear, counts per track.
- `stats`: totals and top artists, albums and tracks for a period.
- `mixes`: the definitions above as queries, summaries (with empty ones left out) and track lists.
- `rules`: the rule model, validation with the messages above, and translation to SQL with bound
  parameters only. Field names map to fixed column expressions; user text never becomes SQL.
- `smart`: create, edit, delete, list, track lists and preview counts.

### Schema

The server and the device catalog get the same tables in their own migrations. On the device there
is one user, so `user_id` is always 0.

```sql
CREATE TABLE favourites (
    user_id    INTEGER NOT NULL,
    kind       TEXT NOT NULL CHECK (kind IN ('track','album','artist')),
    item_id    INTEGER,              -- NULL while the item is missing after a rescan
    item_key   TEXT NOT NULL,        -- tracks: file path + start ms; albums: artist + title + release key; artists: name
    added_at   INTEGER NOT NULL,
    PRIMARY KEY (user_id, kind, item_key)
) STRICT;

CREATE TABLE plays (
    id          TEXT PRIMARY KEY NOT NULL,
    user_id     INTEGER NOT NULL,
    track_id    INTEGER,             -- NULL once the track leaves the library
    track_key   TEXT NOT NULL,       -- file path + start ms, to relink after a rescan
    started_at  INTEGER NOT NULL,    -- ms since epoch
    played_ms   INTEGER NOT NULL,
    counted     INTEGER NOT NULL,    -- 1 = play, 0 = skip
    title       TEXT NOT NULL,
    artist      TEXT NOT NULL,
    album       TEXT NOT NULL
) STRICT;
CREATE INDEX plays_user_time ON plays (user_id, started_at DESC);
CREATE INDEX plays_track ON plays (user_id, track_id, counted);

CREATE TABLE smart_playlists (
    id         TEXT PRIMARY KEY NOT NULL,
    user_id    INTEGER NOT NULL,
    name       TEXT NOT NULL,
    rules      TEXT NOT NULL,        -- JSON SmartRules
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;
```

On the server `user_id` references `users(id) ON DELETE CASCADE`. Triggers relink favourites and
plays by key when a rescan adds the track, album or artist again, as playlist entries do. Removing a
user deletes all of their rows.

### Server API

All paths are under `/api/v1` and need a signed-in user. Errors use the usual body. Another user's
smart playlist answers 404. Scoped API tokens need `read` to read, and `read` and `stream` to change
anything or send plays, as for playlists.

```ts
type FavouriteKind = "track" | "album" | "artist";
Play { id: string; trackId: number | null; track: Track | null; startedAt: number; playedMs: number;
       title: string; artist: string; album: string }
NewPlay { id: string; trackId: number; startedAt: number; playedMs: number; counted: boolean }
Stats { period: "week" | "month" | "year" | "all"; listenedMs: number; plays: number;
        artists: { artist: Artist; plays: number }[]; albums: { album: Album; plays: number }[];
        tracks: { track: Track; plays: number }[] }
MixSummary { id: string; kind: "mix" | "smart"; name: string; description: string;
             trackCount: number; durationMs: number; artworkIds: number[] }
Rule { field: string; op: string; value: string | number | boolean | [number, number] |
       { amount: number; unit: "days" | "weeks" | "months" } }
SmartRules { match: "all" | "any"; rules: Rule[]; sort: string; limit: number | null }
SmartPlaylist { id: string; name: string; rules: SmartRules; updatedAt: number }
```

| Request | Body | Answer |
| --- | --- | --- |
| `GET favourites?kind=` | — | `{tracks}` / `{albums}` / `{artists}` with `addedAt`, newest first |
| `PUT favourites/{kind}/{id}` | — | 204 |
| `DELETE favourites/{kind}/{id}` | — | 204 |
| `POST favourites/check` | `{kind, ids}` | `ids` that are favourites |
| `POST plays` | `{plays: NewPlay[]}` (at most 5,000) | `{recorded}` |
| `GET plays?before=&limit=` | — | `{plays: Play[], next}` counted plays, newest first |
| `DELETE plays/{id}` | — | 204 |
| `DELETE plays` | — | 204 (clears history) |
| `GET stats?period=` | — | `Stats` |
| `GET mixes` | — | `MixSummary[]` (mixes, then smart playlists) |
| `GET mixes/{id}/tracks` | — | `Track[]` |
| `GET smart-playlists/{id}` | — | `SmartPlaylist` |
| `POST smart-playlists` | `{name, rules}` | `SmartPlaylist` (201) |
| `PUT smart-playlists/{id}` | `{name, rules}` | `SmartPlaylist` |
| `DELETE smart-playlists/{id}` | — | 204 |
| `POST smart-playlists/preview` | `{rules}` | `{trackCount, durationMs}` |

- `NewPlay.id` is made by the app, so a batch sent twice records each play once.
- Plays with a `trackId` that no longer exists are kept with `trackId: null`, using the app's text.
  Their `startedAt` may not be in the future (more than 5 minutes ahead answers 422).
- Smart playlist ids appear in `mixes` as `smart:<id>`; ready-made ones are `mix:<name>` and
  `mix:artist:<id>`.
- At most 200 smart playlists per user.

### App

- The bridge exposes the same calls for both libraries. Server music goes to the API; This device
  goes to Tauri commands with the same bodies, as for playlists.
- The Rust playback layer tracks played time per queue entry and emits a play when a track counts
  or is left. Server plays are sent at once, or wait in `pending-plays.json` when the server can't
  be reached. Device plays go to the catalog. Pause history is checked first.
- Server receivers record through the same counting code on the server.

## Testing

- Crate tests on both schemas: favourites and relinking after a rescan, recording and listing by
  day, clear and remove, stats periods, each mix including the skip filter and the daily seed, and
  each rule field and operator.
- Golden SQL tests for all vs any, date ranges and "not in the last" including never played.
- The counting rule against simulated progress: pauses, seeks, Repeat one, short tracks, skips.
- Server API tests: scopes, other users' items, duplicate play ids, the batch limit, preview.
- UI tests: hearts (optimistic and reverting), the You tab, History grouping and clear, Stats, the
  smart playlist editor's validation and live count.
- Manual checklist: offline plays sent later with their times, a server receiver recording plays,
  pause history on one device only.
