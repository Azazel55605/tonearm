# Phase 12 provider and ambient audio UI handoff

The server migration adds five providers. They start disabled, require no
provider login and need no extra container, credentials or volume. The desktop
and Android apps can also generate sound with no server configured. The
app and admin screens are in place. See the [ambient mixer plan](ambient-mixer-ui-plan.md)
and [device checks](testing/manual-checklist.md#expanded-providers).

## Where to connect the screens

| Surface | Work for the UI |
| --- | --- |
| Server admin | In [api.ts](../ui/packages/admin/src/api.ts) and [Providers.tsx](../ui/packages/admin/src/pages/Providers.tsx), extend the provider names below. Give each source Enable, Browse, Search and Test playback. Show public access or generated audio. Skip the link, account, quality preference and disconnect forms for all five. |
| Desktop and phone library | Extend `AppProvider` in [bridge.ts](../apps/tonearm-app/src/bridge.ts) and the name map, `isAppProvider`, item and browse types in [providers.ts](../apps/tonearm-app/src/providers.ts). Use the existing `providerReady` check and provider tabs in [Streaming.tsx](../apps/tonearm-app/src/Streaming.tsx). Allow horizontal navigation with seven services enabled. Only offer `ProviderAccount` for YouTube Music and TuneIn. |
| Radio and recordings | In `ProviderScreen`, keep ordinary Play and queue actions. Add Quality to stations with `formats` and a preferred format selector to Archive albums. Render Archive attribution on the album and track details. |
| Now playing | Use the current station's opaque ID to read live metadata. Update the title line on desktop, phone, mini player and Listening Room without replacing the queue entry. Keep the station name visible. |
| Ambient mixer | Give Ambient sound an entry outside the online-only Streaming gate in [TonearmApp.tsx](../apps/tonearm-app/src/TonearmApp.tsx). Show it on This device even when no folders or server exist. Open the same mixer from the server's Ambient sound tab. |
| Outputs | Use a local mix for this device or a direct receiver. Use a server mix for shared receivers and remote players. Convert local mixes before sending a queue to a shared target in [useCastPlayer.ts](../apps/tonearm-app/src/useCastPlayer.ts). |
| Android Auto | The native catalogue already reads enabled collections, categories and tracks. It does not need a web view. Keep editing and saving mixes on the phone. |

## Server contract

All paths below are relative to `/api/v1/`. In the app use `server.get<T>(path)`
and `server.send<T>(method, path, body)`. In admin keep the existing session
and CSRF handling. A server admin enables a source with
`PUT providers/{provider}` and `{"enabled":true}`. Success returns 204.
Refresh `GET providers` afterwards. For all five, `configured` is true,
`linked` is false and `access` is `"playback"` when enabled. Older servers
omit the new rows. Local generation is independent of these switches.

| Provider ID | Display name | Root collections in `collections` | Child requests |
| --- | --- | --- | --- |
| `sunshine` | SUNSHINE LIVE | `stations` | `kind=quality&id=live`, using the station ID |
| `orf` | ORF Sound | `stations`, `regions`, `replay`, `podcasts` | `kind=quality&id=fm4` for live radio. Open a station under Catch-up for broadcast days or Podcasts for shows. |
| `ard` | ARD Sounds | `stations`, `broadcasters`, `programmes` | `kind=category&id=wdr` for live radio. Open a channel under Programmes for shows. |
| `archive` | Internet Archive | `audio`, `concerts` | `kind=album&id=…&format=flac` or `format=mp3` |
| `ambient` | Ambient sound | `sounds` | `POST providers/ambient/mix` for a custom track |

- `GET providers/{provider}/browse?kind=…` and `GET providers/{provider}/search?q=…`
  require read access and return `{items, next}`. Pass a non-null `next`
  back as `cursor` on the same request. Archive search and its two root
  collections page in groups of 30. Encode all parameters with `URLSearchParams`.
- `GET providers/search?q=…` remains an explicit online search. It returns
  `{provider, items, error}[]` with the first results per playable source.
  Show failures inside the affected group. Do not send ordinary local library
  queries here. Terms are limited to 256 UTF-8 bytes.
- `ProviderItem` keeps the [existing fields](providers-app-ui.md). Extend it
  with `formats?: string[]` and
  `source?: {url: string, rights: string | null, license: string | null}`.
  `category` and `album` are containers. Use `item.track` for playable rows
  and `artUrl(item.artworkId, 256)` for available artwork. In admin, play
  `item.stream` through the authenticated browser audio element.
- Use `actions.playTracks([item.track], 0)` after checking `item.track`.
  Preserve the returned numeric ID, `fileName` and `provider`. The numeric
  ID belongs to this user. It works with the existing favourites, history,
  queue and cast APIs. Keep download, local analysis and file playlist
  controls hidden. `provider.id` is an opaque string for provider endpoints.
  Avoid inferring file paths or URLs from either ID.
- Streaming needs the stream scope. A disabled source returns 409. A missing
  or restricted recording can return 404. Pass through the server message
  when a station or external service fails. Keep other sources usable.

## Live radio

The packaged catalogue includes 68 [SUNSHINE LIVE channels](https://stream.sunshine-live.de/),
12 [ORF stations](https://sound.orf.at/) including [FM4](https://fm4.orf.at/story/frequenzen-streams100)
and all nine regional stations, and 30 stations in nine broadcaster groups
under ARD Sounds. These are selected public live streams, including published
[BR](https://www.br.de/service/m3u-livestreams-100~attachment.pdf) and
[NDR](https://www.ndr.de/service/Die-Radio-Livestream-Links%2Clivestreams101.html)
links. Availability can change. Show the [ARD regional notice](https://hilfe.ard.de/ard-sounds/radio-und-livestreams-as/radio-livestreams-auf-drittplattformen/)
on the ARD page. The broadcaster sees the server's location. A failure can
also mean a station is offline. The separate recording collections below
use the same provider switches and need no additional account.

Play a station directly for automatic quality. When the source advertises
`quality`, open the child page with the original station ID. The items
on that page are separately playable and retain their quality preference
when favourited. SUNSHINE LIVE offers MP3 192, MP3 128 and AAC 64 kbps.
ORF offers MP3 192 and MP3 128 kbps. Use the actual stream reading below
for the current codec and bitrate. A failed preference can fall back.

```ts
type LiveInfo = {
  station: string | null
  streamTitle: string | null
  artist: string | null
  title: string | null
  codec: "MP3" | "AAC" | null
  bitrateKbps: number | null
  updatedAt: number | null // Unix milliseconds
}

const ref = current?.provider
if (ref?.live) {
  const key = encodeURIComponent(ref.id)
  const info = await server.get<LiveInfo>(
    "providers/" + ref.provider + "/now-playing/" + key
  )
}
```

Poll only for the active station while the UI is visible, about every 10–15 s.
Discard late replies after changing stations or accounts. Reading this endpoint
does not start a stream. Values can all be null. Metadata is cached by provider
and station for up to 90 seconds after the last reading. Prefer the artist and
title when present, then `streamTitle`, then the station's queue title.
Metadata is plain text. The same calls work for TuneIn.

Live radio is audio only. Hide seek, duration, lyrics and progress, and offer
Stop. The server follows bounded M3U and PLS playlists, filters out ICY
metadata from the audio, and tries alternate direct MP3/AAC sources. During
playback it can switch only to the same codec. HLS-only, authenticated and
region-blocked streams may be unavailable.

## Broadcaster recordings

The server advertises `replay` and `artwork` alongside the existing live
capabilities. Start in Streaming on the desktop, phone or TV, in Android
Auto's provider list, or in the admin provider browser.

- **ORF Sound → Catch-up** starts at `providers/orf/browse?kind=replay`.
  Choose one of the 12 stations, a broadcast day and a programme. Each
  `category` opens with its own returned ID. The calendar covers today and
  the preceding 30 days. [ORF Sound](https://sound.orf.at/) groups some
  overnight programmes with the previous broadcast day. The schedule shows
  Austrian airtime. Only completed, unexpired broadcasts marked on demand
  and free of geo protection are listed. Each programme opens as an
  `album`. Play queues its published sections in order. Tonearm preserves
  ORF's cuts and identifies each section by its start time.
- **ORF Sound → Podcasts** starts at `providers/orf/browse?kind=podcasts`.
  Choose a channel and a show. The server pages the available podcast
  episodes in groups of 30 and looks up the current MP3 enclosure by
  episode GUID at playback. A podcast can expire independently of a
  broadcast with the same title.
- **ARD Sounds → Programmes** starts at `providers/ard/browse?kind=programmes`.
  The [ARD catalogue](https://api.ardaudiothek.de/docs/) supplies channels
  (`category`), shows (`album`) and episodes (`track`). Use the returned
  `next` cursor to load older episodes. A page covers up to 30 entries
  before availability filtering. An empty page can still have a cursor.
  Published HTTPS MP3 streams are supported. Download-only entries,
  future episodes and expired links are excluded.
- Streaming search covers live stations, ORF broadcasts, podcasts and
  ARD shows and episodes. This opt-in search sends the query to the
  enabled broadcasters. A search outage leaves matching local station
  entries available. Normal file library searches stay local.

Follow each item's `kind` and opaque `id` with the usual browse request.
For playback use `track` in the apps or the authenticated `stream` link
in admin. The track is a finite MP3 with `provider.live: false`, duration
and artwork when available. Skip polling live metadata. Queueing, seeking,
favourites, history and casting use the usual provider track APIs.

Favourites save a reference. Tonearm checks current metadata before
opening playback or serving a new range. A withdrawn or expired recording
can return 409. A refused media request can return 502 with a location
message. Tonearm uses the server's network location and never substitutes
a live stream. The receiver path stages finite audio temporarily, subject
to the same 512 MiB and 90-second preparation limits as Internet Archive.
Recordings cannot be saved as offline downloads.

The opt-in test browses both catalogues, decodes a sample of each type
of recording and compares overlapping MP3 byte ranges.

```sh
cargo test --locked -p tonearm-server --lib recordings::public_replays -- --ignored --nocapture
```

## Internet Archive

```ts
const params = new URLSearchParams({ kind: "album", id: item.id, format: "flac" })
const page = await server.get<ProviderPage>("providers/archive/browse?" + params)
```

Search returns albums from public audio and live concerts. Use the album ID
as supplied, including periods. On the album page, the server groups
alternate files according to [Archive metadata](https://archive.org/developers/md-read.html).
A recording can offer `formats: ["flac", "mp3"]` or just one. FLAC is preferred
by default. Refetch the album with `format=mp3` for a smaller stream.
The server retains tracks available only in the other format. Display the
actual `track.format.codec` on each row. The two encodings have distinct
numeric IDs. A preferred format change applies to new queue additions.

Show `source.url` as “View on Internet Archive”, the supplied `source.rights`
as plain text, and a license link if supplied. Keep source and rights visible
when choosing a recording. Public items can have different terms. Restricted
items, private files and their derivatives are filtered. A catalogue hit can
have no eligible files after the metadata check. Show an empty state and
the original item link. A missing duration does not mean live radio.
Seeking uses authenticated byte ranges. Receiver preparation may use a
temporary copy of up to 512 MiB per recording, with a 90-second preparation
timeout. Try MP3 for large concert files.

## Ambient sound

See the [expanded mixer contract](ambient-v2.md) for quality, the phone
power warning, live preview, per-layer controls and 18 starter presets.
The [34-sound mixer plan](ambient-mixer-ui-plan.md) describes the additional
28 layers, 84 more presets and control catalogue. The minimal calls below
still work.

Use a name field, six level controls, a length, Save, Delete, Play, and the
existing sleep timer. The presets and local track commands work on desktop
and Android even while signed out or offline. Use the native defaults for
the six starter mixes.

```ts
import { invoke } from "@tauri-apps/api/core"
import { server, sleep, type Track } from "./bridge"
import type { ProviderItem } from "./providers"

type Mix = {
  white?: number
  pink?: number
  brown?: number
  ocean?: number
  rain?: number
  wind?: number
  minutes?: number
}
type Preset = { name: string, mix: Mix }
type LocalSound = Track & { ambient: Required<Mix> }

const { builtins, saved } = await invoke<{ builtins: Preset[], saved: Preset[] }>(
  "ambient_get"
)
const preset = { name: "Coast", mix: { ocean: 65, brown: 25, minutes: 90 } }
const afterSaving = await invoke<Preset[]>("ambient_save", { preset })
const afterDeleting = await invoke<Preset[]>("ambient_delete", { name: preset.name })

// This device or a direct receiver on the LAN.
const local = await invoke<LocalSound>("ambient_track", { preset })
actions.playTracks([local], 0)

// Server-hosted playback, including shared receivers and Tonearm Connect.
const hosted = await server.send<ProviderItem>("POST", "providers/ambient/mix", preset)
if (hosted.track) actions.playTracks([hosted.track], 0)

// Optional, after starting playback. The normal timer menu also works.
await sleep.set("minutes", 30)
```

The snippets show separate actions. Run only the chosen action. The native
commands take `{preset}`. The HTTP POST body is the preset itself. The POST
needs read and stream permissions and the server's `ambient` switch enabled.
It returns a single `ProviderItem` with a server track. Server browsing
`providers/ambient/browse?kind=sounds` returns 34 individual sounds and 16 soundscapes.
Use `ambient_get` locally or `GET providers/ambient/catalogue` for the new
control descriptors and eight editable [soundscapes](ambient-soundscapes.md).
No server is needed for local playback.

- Levels are integers from 0 to 100. Omitted layers are silent. Additional
  layers present in `settings.layers` inherit their default level. At least one
  must be above zero. Levels totalling over 100 are scaled proportionally.
  Duration is 1–360 whole minutes and defaults to 60. The sleep timer runs
  independently and supports 15, 30, 45 or 60 minutes, end of track, end of
  album and cancel.
- Names are trimmed, case-sensitive, 1–64 characters, without control
  characters. Save replaces the same name. Save and delete return the new
  list of up to 128 local presets, excluding built-ins. The app writes
  `ambient.json` in its config directory. Presets stay on the device.
- A queued mix is a snapshot. Play again to queue edited settings. Use
  `ambient_preview` to audition edits on the current local track. Local
  tracks carry `ambient` and an opaque negative ID. The device keeps a
  small recipe in its catalog, independent of the named preset. The previous
  packed IDs still work. Keep the full track in the queue. Use Save preset
  in place of library hearts for these local sounds. Hide track library
  links, lyrics, downloads, file playlists and analysis. They produce no
  device play records.
- App-managed casting serves local IDs directly to WAV-capable receivers.
  For a shared receiver or another player, register `{name: track.title,
  mix: track.ambient}` and replace the local item with the returned positive
  track before sending the queue. Keep server IDs for favourites and history.
  The server exposes the recipe as `track.provider.ambient`.
- Local sound is generated in stereo, 5.1 or 7.1 at the selected precision.
  The server streams WAV or, for streams larger than the WAV size limit,
  seekable CAF. Direct and hosted receivers receive WAV within their
  limits. No full audio file is written. Audio-only playback needs no encoder.
  For server-hosted Chromecast and compatible UPnP screens, use the existing
  receiver display mode, glow and encoder settings. Listening Room and
  Visualizer feed the same recipe to FFmpeg at 48 kHz, with the default
  artwork treatment when no cover exists.

## Verification

The regular Rust tests use deterministic fixtures. To check a few actual
streams, current metadata and Internet Archive catalogue and range support
from the machine running the test, run the opt-in check below. It makes
public network requests without provider credentials. Inspect the reported
codecs because a station can fall back to another quality.

```sh
cargo test --locked -p tonearm-server --lib expanded::public_sources -- --ignored --nocapture
```
