# Phase 21 · Personal discovery and radio

Open **You → Discover** on desktop or phone, or **Discover** on Android TV.
A [saved radio station](radio.md) draws a fresh queue for one listener.
A **scheduled station** plays the same programme for everyone who tunes in.
Use **Start radio** for your own queue and **Join live** to listen together.

## App screens

| Surface | What you can do | Entry point |
| --- | --- | --- |
| Desktop sidebar and phone You tab | Browse For you, Rediscover, Unheard, mixes, smart playlists, recipes and stations. Use the library picker to switch between server and device music. | [You.tsx](../apps/tonearm-app/src/You.tsx), [Discover.tsx](../apps/tonearm-app/src/Discover.tsx) |
| Track, album, artist, folder and playlist menus | Choose **Build a mix from here** to start with that source. | [ItemMenu.tsx](../apps/tonearm-app/src/ItemMenu.tsx) |
| Mix builder | Change the filters beside the preview on desktop or open **Filters** on a phone. Check the duration, reasons and fades, replace or reorder tracks, then play or save. | [MixBuilder.tsx](../apps/tonearm-app/src/MixBuilder.tsx), [mix.ts](../apps/tonearm-app/src/mix.ts) |
| Scheduled stations | See what's on, what's next and recent tracks. Request music where enabled. Owners can edit the schedule, choose a cover and invite listeners. | [ScheduledStations.tsx](../apps/tonearm-app/src/ScheduledStations.tsx), [live.tsx](../apps/tonearm-app/src/live.tsx) |
| Player bar, Now Playing and Queue | Follow the shared programme or choose **Leave**. A private pause unlocks queue controls. **Rejoin live** catches up to the station. | [tunerStore.ts](../apps/tonearm-app/src/tunerStore.ts) |
| Settings → Music on this device | Enable **Analyse music for Discover** to see progress. Analysis uses extra battery and starts off. | [SourcesUi.tsx](../apps/tonearm-app/src/SourcesUi.tsx) |
| Track Info | See available measurements and texture hints. | [analysis.ts](../apps/tonearm-app/src/analysis.ts) |
| Android TV | Use the remote to play picks and recipes or join and leave a station. Create and edit recipes and schedules on a phone or desktop. | [TvDiscover.tsx](../apps/tonearm-app/src/tv/TvDiscover.tsx) |

The server analyses the library after scans. Existing folder exclusions apply
when selecting music and publishing a station. Listening preferences and
station membership stay with the account.

## Discovery and mix builder

Use `const api = useListeningApi(scope, connected)?.discovery` from
[listening.ts](../apps/tonearm-app/src/listening.ts). Scope is `"server"` or
`"device"`. Reset pending previews and selected sources on a library or account
change. The server API is absent when disconnected. The device index works
without a server. Track, artist, album and folder root IDs on the device are
negative. Playlist and recipe IDs are strings.

| Call | Route relative to /api/v1/ or local_send | Result |
| --- | --- | --- |
| `api.picks(recipe?)` | POST discovery/picks with a recipe or `{}` | Up to 30 ranked entries, UTC daily seed, no transition list |
| `api.preview(draw?)` | POST discovery/preview with a draw or `{}` | Fresh mix or an edited order, including fade plans |
| `api.list()`, `api.get(id)` | GET discovery/recipes or discovery/recipes/{id} | Saved recipes with resolved sources and `available` |
| `api.create(name, recipe)`, `api.update(id, name, recipe)` | POST discovery/recipes or PUT discovery/recipes/{id} | Saved recipe |
| `api.remove(id)` | DELETE discovery/recipes/{id} | 204, returned as null |
| `api.savePlaylist(name, preview, description?)` | POST playlists | The existing playlist with the exact displayed order |

Read scope covers picks, previews and lists. Writes also need stream scope.
Recipes belong to the current account or device. A name has 1–200 characters.
Each library owner can save up to 100 recipes. A recipe stores the settings.
Opening it again draws a fresh selection. Use a playlist for an exact order.
An unavailable recipe can be edited. Avoid starting it with retired IDs.

```ts
const recipe: MixRecipe = {
  sources: [{ kind: "artist", id: 12 }],
  minutes: 45,
  curve: "rising",
  discovery: 65,
  fadeSeconds: 6,
};
const first = await api.preview({ recipe });
const trackIds = first.entries.map(({ track }) => track.id);
const revised = await api.preview({
  recipe,
  seed: first.seed,
  trackIds,
  replaceId: trackIds[1],
  exclude: previouslyRejectedIds,
});
player.playTracks(revised.entries.map(({ track }) => track), 0);
```

Only enable Replace on a populated row. Use the existing routed player's
`playTracks` for mixes, including casts. Refresh the playlist store after
saving. For drag reordering, send the complete `trackIds` without `replaceId`.
Keep the current preview on a failed replacement. An empty generated result
means no track fit the filters. Debounce edits and discard stale replies.

| Recipe field | Default | Behaviour |
| --- | --- | --- |
| `sources`, `onlySources` | `[]`, false | Up to 12 [RadioSeed](../apps/tonearm-app/src/radio.ts) values. Restrict to their union or use them as examples. Restricting requires a source. |
| `mode` | `forYou` | `unheard` requires zero counted plays. `rediscover` requires a counted play more than 90 days ago and none since. Show a short explanation when there is too little history. |
| `minutes` | 45 | 1–480, approximate. Whole tracks only. Maximum 250 unique tracks. Picks use a count limit. |
| `discovery` | 50 | 0–100 from familiar to adventurous. Favourites, listening frequency, recency and similarity influence the result. Three skips with no counted play in 90 days remove a candidate. |
| `minBpm`, `maxBpm` | null | Optional inclusive bounds, 30–240. An active bound excludes unknown tempo. The analyser currently estimates 60–200 BPM and can choose half or double time. |
| `curve` | `balanced` | `rising`, `falling`, `peak` and `steady` prefer measured energy along the timeline. |
| `fadeSeconds` | 6 | 0–15. Use the selected output's actual fade setting for a comparable preview. Zero disables overlap in the estimate. |

A draw can include `seed` (unsigned 32-bit), `exclude` (up to 500 IDs),
`trackIds` (up to 250 unique IDs) and `replaceId` (one member of that order).
Pinned entries survive changes to the filters. Keep the seed for an edit and
omit it for **Shuffle again**. A seed is repeatable with unchanged inputs,
analysis and listening history.

Each `MixPreview` includes `entries[{track,reasons,profile}]`, `durationMs`,
`coverage{analysed,total}`, `seed` and `transitions`. Show the first reason
inline and the rest under **Why this track?**. Coverage refers to eligible
library tracks before the mix filters. Pairs use `from`, `to`, `overlapMs`,
`reason` and a nullable `plan`. A smart plan gives `startMs` on the outgoing
track, `lengthMs`, `confidence` and `downbeat`. Other reasons are `fixed`,
`album`, `format`, `short` and `off`. Preview uses the [smart fade planner](smart-fades.md).
Actual playback still obeys the output settings, decoder compatibility,
buffer readiness and receiver limitations. Saving a recipe leaves DSP settings unchanged.

### Analysis controls and track details

Read `useDevice().discovery` and use the store from `useDeviceStore()`.
Call `store.act({ kind: "discovery", enabled })`. The usual
`local-library-changed` event updates `{enabled, running, pending}`. Offer the
toggle when that object exists. Explain that reading the whole library can
use extra battery and storage bandwidth. Turning it off stops further analysis
and keeps completed results. Loudness has its own switch and shares the decoder
when both measurements are needed. Device analysis stays local.

Server analysis backfills older libraries in the background. New files get
one decode pass. The profile uses short onset windows with tempo voting,
whole-track energy, pitch classes and spectral measurements. The separate
intro and outro still drive fades. Missing measurements fall back to tags,
favourites and history. No audio is sent to an external analysis service.

`trackAnalysis(id).profile` is optional and nullable. It contains nullable
`bpm` and `key`, plus `energy`, `rhythm`, `bass`, `midrange`, `brightness`
and `tonal` on relative 0–100 scales. Prefer this profile for whole-track
values. Silence, unsupported files and pending work can lack a profile.

Server `textureHints` gives `textures` from `percussive`, `sustained`,
`bassForward` and `bright`. These describe the recording. A sustained
midrange tone can come from a voice or an instrument. The server therefore
uses `vocals: "lyrics"` for lyric evidence, `"instrumentalTag"` for an explicit
tag or title marker and `"unknown"` for missing or conflicting evidence.
Keep these as optional hints. There is no trained singer or instrument classifier.

## Scheduled radio

Import `broadcasts` and `tuner` from [broadcasts.ts](../apps/tonearm-app/src/broadcasts.ts).
Use only with a connected server account. The server holds the station and
its clock. Each listener uses their own streaming permission.

```ts
const station = await broadcasts.create({
  name: "Kitchen FM",
  timeZone: "Europe/Vienna",
  programmes: [
    { name: "Morning", days: [1, 2, 3, 4, 5], minute: 420, source: { kind: "playlist", id } },
    { name: "Weekend", days: [6, 7], minute: 540, source: { kind: "recipe", id: recipeId } },
  ],
});
await tuner.join(station.id);
```

| Call | Route | UI behaviour |
| --- | --- | --- |
| `broadcasts.list()`, `broadcasts.get(id)` | GET broadcasts or broadcasts/{id} | Read scope. A detail with `owner: true` includes sources, `members` and the count of `unavailable` slots. Invited listeners see the timetable. |
| `broadcasts.create(draft)` | POST broadcasts | Private, requests off by default. Returns owner detail with revision 1. |
| `broadcasts.update(id, revision, draft, refresh?)` | PUT broadcasts/{id} | On conflict reload before editing. Refresh explicitly draws the sources again. |
| `broadcasts.remove(id)` | DELETE broadcasts/{id} | Confirm deletion first. |
| `broadcasts.invite(id, username)`, `broadcasts.revoke(id, userId)` | PUT broadcasts/{id}/members or DELETE broadcasts/{id}/members/{userId} | Exact Tonearm account name. An invited listener may also leave the membership with their own user ID. |
| `broadcasts.request(id, trackId)` | POST broadcasts/{id}/requests | When enabled, show the returned `startMs` and `endMs`. Refresh the live view. |
| `broadcasts.live(id)` | GET broadcasts/{id}/live | Current programme, position, queue, recent tracks and next change. Empty queue and null position mean off air. |

All operations beyond list and detail require read and stream scopes.
Station and programme names have 1–100 characters. Allow 20 stations per
owner and 1–24 programmes per station. Use an IANA zone, Monday 1 through
Sunday 7, and a local minute from 0 to 1439. Reject two starts at the same
time on the same day. An optional `artworkId` references a server album cover.
Fall back to current track art when absent.

Programme sources accept `{kind:"tracks",trackIds}` or `{kind,id}` with kind
`playlist`, `mix` (including `smart-…`), `recipe` or `station` (saved radio).
Publishing freezes each selection in order, 1–500 tracks per programme and
2,500 total. Use indexed server files with known durations of 1 second to
24 hours. Show a missing raw track slot (ID 0) as unavailable. Confirmed
folder moves and rescans use file and CUE offset identities for relinking.

The current programme begins at publication and repeats until the next
scheduled start, even across midnight. A new programme can cut the final
track short. Renaming, changing cover or toggling requests preserves the
clock. Changing times, zone, order or sources, or using Refresh, republishes
the schedule and clears requests. Explain that before saving. Changing a
source playlist alone leaves the published station unchanged.

Requests are restricted to the owner and invited accounts. Allow one pending
request per account, one per track and 20 total, up to 30 minutes per track.
Accepted requests play in order at track boundaries. A request that would
cross a programme change returns a conflict. Turning requests off removes
pending requests. Losing access hides the station at the next check.

### Player integration

- `await tuner.join(id)` calls `broadcast_join`. It loads the local native
  player at the current position. This works independently of whether
  Tonearm Connect remote control is enabled. Choose local output and leave
  any listening room first.
- `await tuner.get()` calls `broadcast_get` and returns an ID or null.
  `await tuner.leave()` calls `broadcast_leave` and stops the active live
  session. Subscribe with `tuner.onChange(refresh)` and
  `tuner.onError(showNotice)`. Both resolve to unlisten functions. Read
  status on mount and after returning from the background.
- A pause, seek or queue edit leaves live follow. Rejoin explicitly to
  catch up. The native worker refreshes the next tracks, checks drift and
  retries transient connection loss while the webview sleeps. It suppresses
  crossfades so station time stays consistent. The server clock can advance
  for months without an open app or active decoder.
- `live.queue[0]` is the current item, followed by up to five more.
  `live.recent` is newest first, up to five. Each item includes a full
  `track`, `programme`, `requested`, `startMs` and `endMs`. Times including
  `serverTimeMs`, `nextProgrammeMs` and `publishedMs` are Unix milliseconds.
  `positionMs` is relative to the current track. Advance a visible progress
  indicator with a monotonic timer. Refresh the display near a boundary or
  after a request. The UI never needs to reload the audio queue on a timer.
- The clock is a common programme position. Output buffers, network latency
  and seeking can differ across listeners. Continuous follow targets the
  native desktop, phone or TV player. A transfer to a receiver carries a
  finite queue. Keep **Join live** local until the receiver can follow the
  schedule itself. Ordinary mixes and [radio](radio.md) retain their existing
  target routing.

See the [manual checks](testing/manual-checklist.md#personal-discovery-and-radio).
