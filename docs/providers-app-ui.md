# YouTube Music and TuneIn in the desktop and Android apps

See [Phase 12](phase-12-providers.md) for the additional radio services,
live title and bitrate readings, Internet Archive and the ambient mixer.
The types below describe the original two-provider integration.

The native backend uses the existing [bridge](../apps/tonearm-app/src/bridge.ts).
Build the updated server and app together. Enable the providers and link YouTube
Music in [server admin](providers.md) with the same Tonearm account the app uses.
There is no extra service, client cookie or playback token to set up.

## First playable result

```ts
import { artUrl, library, server, type Track } from "./bridge"

const page = await server.get<ProviderPage>(
  "providers/ytmusic/search?" + new URLSearchParams({ q: query.trim() })
)
const songs = page.items.flatMap(item => item.track ? [item.track] : [])
if (songs.length) actions.playTracks(songs, 0)
```

Run playback in response to the user's choice. Use the existing `actions` in
[TonearmApp](../apps/tonearm-app/src/TonearmApp.tsx) or the `onPlay` and
`onQueue` props below it. The player chooses the active output. Keep the
returned track intact, including `fileName`, `album.id` and `artworkId`.
The native engine and receiver relay open the audio themselves.

## Where to connect the UI

| Surface | Data and actions |
|---|---|
| Server Library on desktop and phone | In [LibraryScreen](../apps/tonearm-app/src/screens.tsx), add provider entries when `source.kind === "server"`. Keep them accessible even with no scanned albums. Each entry opens the provider's `collections`. Hide these entries in This device and Downloads. |
| Search | In `SearchResults` keep `library.search(q)` for files. Offer external search explicitly. Show provider groups independently of the local empty state and errors. Ignore late replies when the query, server or signed-in account changes. |
| Provider page | Use the same page for a collection, album, artist, playlist or radio category. Keep `provider`, `kind`, `id` and `cursor` in navigation state. Use `artUrl(item.artworkId, 256)` for cards. |
| Track and station menus | In [ItemMenu](../apps/tonearm-app/src/ItemMenu.tsx) keep Play, Play next, Add to queue, Favourite and Details. Use provider links for artist and album navigation. Hide file location, download, local analysis and Add to playlist for these tracks. Apply the same rules in History and Favourites. |
| Both Now Playing screens | Display the provider name and cover. Reuse the current lyrics effect and Signal Path. Skip `useAnalysis` for remote tracks. For `track.provider?.live` display Live, hide seeking, elapsed/total progress and lyrics, and offer a way to leave the station. |
| Settings on either device | Show per-user quality or the public TuneIn username. Keep the global enable switch and YouTube Music sign-in in server admin. Refresh status after saving or unlinking. |

## Types to add in the app

Extend the existing `Track` interface with `provider?: ProviderRef`. File and
device tracks omit this property. The following types describe server JSON.

```ts
type AppProvider = "ytmusic" | "tunein"
type ProviderStatus = {
  provider: AppProvider | "tidal"
  enabled: boolean
  configured: boolean
  linked: boolean
  access: "off" | "login" | "catalog" | "playback"
  username: string | null
  quality: "normal" | "high" | "lossless" | "max" | null
  collections: string[]
  capabilities?: string[]
}
type ProviderRef = {
  provider: AppProvider
  id: string
  live: boolean
  artistId: string | null
  albumId: string | null
  explicit: boolean | null
  lyricsAvailable: boolean | null
}
type ProviderItem = {
  provider: AppProvider
  kind: "track" | "station" | "album" | "artist" | "playlist" | "category"
  id: string
  title: string
  subtitle: string | null
  artworkId: number | null
  artwork: string | null
  durationMs: number | null
  live: boolean
  stream: string | null
  track: Track | null
}
type ProviderPage = { items: ProviderItem[], next: string | null }
type SearchGroup = {
  provider: AppProvider
  items: ProviderItem[]
  error: string | null
}
```

`item.id` is an opaque provider string. Use the tuple `provider, kind, id`
for browsing. `item.track.id` is the numeric Tonearm ID for playback, hearts,
history and queue restoration. It is stable per server account and safe as a
JavaScript number. Preserve all digits. Avoid bitwise casts, and reset caches
on account changes. A null `track` on a song or station means unavailable.
A container always has a null `track`.

## Status, search and browsing

All paths below are relative to `/api/v1/`. The Rust commands are
`api_get({path})` and `api_send({method,path,body})`. The existing `server.get`
and `server.send` wrappers handle them. Reads require read access. Playback
needs stream access. Personal writes require both.

```ts
const statuses = await server.get<ProviderStatus[]>("providers")
const ready = statuses.filter(s =>
  s.access === "playback" && s.capabilities?.includes("queue")
)
const queryString = new URLSearchParams({ q: query.trim() })
const groups = await server.get<SearchGroup[]>("providers/search?" + queryString)
const radio = await server.get<ProviderPage>("providers/tunein/search?" + queryString)
```

Use either grouped search or a single source per action. Grouped search
queries available YouTube Music and TuneIn sources concurrently. The file
search never forwards terms to either service. A group can have an error
alongside another group's successful results. Limit terms to 256 UTF-8 bytes.
Debounce provider requests and skip empty terms. A missing `capabilities`
means an older server. TIDAL has no native queue capability in this release.
A TuneIn user without a linked profile can still play stations.

```ts
function browse(provider: AppProvider, kind: string, id?: string, cursor?: string) {
  const params = new URLSearchParams({ kind })
  if (id) params.set("id", id)
  if (cursor) params.set("cursor", cursor)
  return server.get<ProviderPage>("providers/" + provider + "/browse?" + params)
}
```

| Source | Root kinds, no ID | Child kinds, pass the remote ID |
|---|---|---|
| YouTube Music | `tracks`, `liked`, `albums`, `artists`, `playlists` | `album`, `artist`, `playlist`, `track` |
| TuneIn | `trending`, `music`, `local`, `talk`, `sports`, `presets` when configured | `category` |

Use the returned `collections` to decide which roots to show. Append pages
by passing `next` as `cursor` on the same query until null. For an album or
playlist, flatten playable entries in order and preserve repeated songs.
Compute the start index in the filtered list. For individual stations prefer
`onPlay([track], 0)`. A live station can continue indefinitely.

## Details, artwork and lyrics

- `server.get<Track>("tracks/" + track.id)` reads saved metadata without an
  upstream lookup. `browse("ytmusic", "track", track.provider.id)` is the
  optional richer lookup for Details. Use `items[0]?.track ?? track`. It
  asks for the matching song and, when available, its album. Keep the
  existing row on failure. Avoid doing this for every search result.
- Display `artist.name`, `album.name`, `year`, `trackNumber`, `durationMs` and
  `provider.explicit` when known. Open `browse("ytmusic", "album", ref.albumId)`
  or `browse("ytmusic", "artist", ref.artistId)` when the string exists.
  The numeric album and artist IDs group playback metadata only.
- `artUrl(track.artworkId, 768)` uses the authenticated artwork handler.
  The server caches JPEG thumbnails. Use the ordinary missing-cover fallback.
  Leave the raw `artwork` and `stream` fields to the admin browser.
- `library.lyrics(track.id)` returns `{synced, source, lines: [{timeMs, text}]}`.
  Show credits from `source`. Timed lines use milliseconds and plain lines
  have null timestamps. A 404 is normal when lyrics are missing. An unqueried
  song has `provider.lyricsAvailable === null`. The legacy `hasLyrics` flag
  may still be false until lookup. Never block playback on lyrics.
- TuneIn returns the station name, an optional current-track or directory
  subtitle, logo, genre and advertised bitrate. These are directory snapshots.
  For live items `durationMs` is null on the item and zero on the queue track.
  A zero duration alone does not identify a live item.

## Playback and persistence

- `actions.playTracks(tracks, index)` and `actions.enqueue(tracks, "next" | "end")`
  work with mixed server tracks. Use the [cast-aware player](../apps/tonearm-app/src/useCastPlayer.ts)
  to support local playback, app-managed receivers and shared server receivers.
  Use the existing play/pause, next and stop controls. Allow time for provider
  resolution. A station opens when selected and cannot seek.
- `cast/queue/tracks?ids=…` accepts at most 200 IDs. Map the returned tracks
  by numeric ID. Missing or foreign provider IDs are omitted. The account
  that added the music can restore details on its other devices. Other
  controllers may operate a shared speaker without accessing that private
  catalogue. Use the same account on both ends for Tonearm Connect transfers.
- Use the existing server track heart and history bridge. These are Tonearm
  favourites and plays. They do not update a provider's likes or playlists.
  Remote albums, artists, file playlists, smart mixes and downloads are
  outside this integration. `fileSize` is zero and `fileName` is a decoder hint.
- The server stages finite YouTube Music audio for receiver ranges and
  conversion, up to 128 MiB per track. Shared Listening Room video can use
  the cover and lyrics. Radio is audio-only. Native local playback streams
  progressively with a bounded in-memory buffer.

## Preferences

```ts
await server.send("PUT", "providers/ytmusic/account", { quality: "high" })
await server.send("PUT", "providers/ytmusic/account", { quality: "normal" })
await server.send("PUT", "providers/tunein/account", { username: publicUsername })
await server.send("DELETE", "providers/tunein/account")
await server.send("DELETE", "providers/ytmusic/account")
```

Each successful write returns `null`. Treat the examples as independent
actions. Confirm unlinking before sending DELETE. It removes the account's
saved link on the server for every device. Changes to quality apply on the
next stream open. Display errors near the affected provider. Preserve the
bridge's `Can't reach the server` prefix for offline handling.
