# Phase 28 · Soundscapes and visual experiments

The renderer, server and device queries, typed clients, visualizer primitives
and screens are in place. The map and universe pages are shared by the app and
the browser player in `components/Explore.tsx`. App paths are relative to
`apps/tonearm-app/src/`. Design paths are relative to
`ui/packages/design/src/`.

## Soundscape timeline

**Ambient sound → Sounds → Soundscapes** includes timelines alongside
the other soundscapes on desktop and phone. Look for **Timelines** in
the mixer preset picker or on the TV's Ambient sound page.
`AmbientSounds.tsx`, `Ambient.tsx` and `tv/TvAmbient.tsx` read these from
`(await ambient.get()).timelines ?? []`. Each item is a `{name, mix}`.
Start with **A passing storm** for a one-minute test. It moves from low tide
to a storm at 24 seconds and back at 54 seconds. **From dawn to dusk** lasts
30 minutes and **The last stop** lasts an hour. Server clients can also use
`GET /api/v1/providers/ambient/catalogue` when the ambient provider is enabled.

**Mixer → Timeline** opens the editor in `TimelineEditor.tsx`. The starting
mix in `Ambient.tsx` owns the timeline. Each change has a destination mix,
a time and a fade length. On TV, select a preset or saved timeline to
review the list of changes before playback.

```json
{
  "name": "Window to shore",
  "mix": {
    "minutes": 2,
    "rain": 45,
    "timeline": [
      { "atSec": 40, "fadeSec": 15, "mix": { "rain": 25, "wind": 15 } },
      { "atSec": 95, "mix": { "ocean": 60, "wind": 12 } }
    ]
  }
}
```

- `AmbientMix` and `AmbientKeyframe` live in `bridge.ts`. The start is time
  zero. Each cue contains a **complete destination**, reached at `atSec` in
  whole seconds. A missing layer fades out. In this example rain plays alone
  through 25 seconds. The final coast holds from 95 to 120 seconds.
- Use `destination(mix)` from `ambientTimeline.ts` to take a flat copy. No
  nested timelines. Allow up to `MAX_CHANGES` (24), strictly increasing, after
  zero and within the track. `fadeSec` is 1 through the time since the prior
  destination. Leaving it out uses that whole interval. Revalidate after
  moving a cue or shortening the track. Every mix needs an audible layer.
- Duration (1–360 minutes), format and output layout belong to the start.
  Hide those controls inside a cue. Positions move through the shortest arc
  for common sounds. The renderer blends two independent rooms and layers
  during a change. The same recipe works when seeking and requesting ranges.
- `timelineAt(mix, positionMs / 1000)` returns `{completed, from, next, progress}`.
  Use the playback clock. `progress` is smoothed, zero during a hold, and
  `next` is null after the final change. Don't schedule track changes in JS.
- `await ambient.inspect(mix)` validates, reports `changes` and includes the
  existing quality and headphone hints. Layer count and total level describe
  the start. Inspect individual destinations for their own counts.
  `ambient.preview(id, mix)` changes a playing local mix and `null` reverts it.
  `ambient.setOverlay(mix, level)` uses the background path.
- Keep `ambient.save({name, mix})` for the editable recipe. Use
  `ambient.track({name, mix})` for local or direct playback and the existing
  `POST /api/v1/providers/ambient/mix` with that body for a server queue.
  A queued track keeps its own snapshot.

## Weather

**Mixer → Weather** is an optional per-session native app feature. No query
runs on launch or during ordinary playback. Use the `weather` export from
`ambientTimeline.ts` on desktop and Android. Hide these controls on clients
without the native commands.

1. Read `await weather.consent()` for `{version, consent, android, offline}`.
   Explain the search and forecast requests before enabling. The three
   switches are independent choices under the main switch. For manual search
   start with `await weather.consent({enabled: true, deviceLocation: false, sharedRooms: false})`.
   Always send the full choice. Disabling resets both optional grants.
2. On explicit search use `await weather.places(query)` (2–100 characters).
   Show up to eight results with name, region and country to disambiguate.
   Keep the selection in memory. Offer **Use current location** separately
   after enabling `deviceLocation`. On Android this requests one foreground
   coarse fix. Desktop uses webview geolocation where available. Always
   leave manual search and plain playback available.
3. Before applying or starting playback, establish where it will play.
   Pass `shared: true` for shared rooms, remote players and receivers. If
   unsure, use true. Require the separate `sharedRooms` permission even for
   a chosen town. Resolve again from the original on an output change.
   Keep the plain and resolved mixes separate.

```ts
const result = await weather.resolve(base, selectedPlace, {
  strength: 65,
  shared: remoteOutput,
});
const playback = { name, mix: result.mix };
```

Use a selected result or the string `"device"` for the second argument.
Strength is an integer 0–100. At 0, skip the request. When `applied` is true,
`current` describes the first forecast hour with `weather_code`,
`wind_speed_10m` (km/h) and `precipitation` (mm). For an existing timeline,
weather adjusts the start and each destination at its hour. A flat mix gets
changes at forecast hour boundaries with up to two minutes of fade. Wind,
rain, thunder and snow can rise above the original settings. Always refresh
from the plain mix to avoid compounding changes. No background polling.

If `applied` is false, `result.mix` is the unchanged base. Reasons are `off`,
`consentOrOffline`, `locationUnavailable` and `forecastUnavailable`. A place
search can reject. Keep Play available, show a short explanation and allow
retry. Invalid recipes still fail validation. Discard outdated results if
the user changes source, destination, place, consent or mix.

**Revoke** calls `await weather.revoke()`. Clear the place, pending UI state
and resolved copy. Revert live preview or replace the active recipe with
the base if the listener wants to stop hearing the variation. An already
queued snapshot contains sound settings only and cannot poll or locate anyone.
Session consent also resets on connection changes. Don't persist searches,
coordinates or grants in presets, names, storage, URLs or diagnostics.

### Weather outside

**Sounds → Weather outside** makes a whole soundscape from the weather and keeps
it in step with the forecast and the sun while it plays. It is the one place
that asks for the forecast repeatedly. `weather.live` in `ambientTimeline.ts`
is its interface, and `weather_live.rs` runs it in the app rather than in the
web view, so it goes on with the screen off.

- The dialog sends nothing. Search and **Play** grant what they need for the
  session, and say so. It follows the device's location or a chosen town.
- While its own track plays on this device, it asks Open-Meteo every 20 minutes,
  or 5 minutes after a failure. Paused, stopped, on another output or behind
  another track, it asks for nothing. Offline it follows the last forecast.
- The location is read once at Play. **Check now** reads it again. There is no
  background location.
- The track holds only sound settings: how it sounds now and the changes planned
  for the coming hours. New plans replace those without a jump. The place is
  only in memory and never in status events.
- A track is at most six hours long, so Play queues four copies.
- Turning the weather off, withdrawing the location it uses or changing servers
  ends it. **Stop following** does too, and the sound goes on as it is.
- Other outputs and TV don't follow the weather yet. They get a mild day without
  the weather, unless **Allow on receivers, rooms and other players** is on.

`tonearm-core`'s `ambient::weather` turns weather, time of day and a listening
place into a mix. It is pure and has the tests for what sounds when.

### External services

The app sends a typed place name to the [Open-Meteo geocoder](https://open-meteo.com/en/docs/geocoding-api)
and sends latitude and longitude rounded to 0.1° to the
[forecast service](https://open-meteo.com/en/docs). It sends no Tonearm server
token. The server's separate artist lookup can send an artist name or ID to
[MusicBrainz](https://musicbrainz.org/doc/Artist), resolve the artist’s
area ID there and send a place name or GeoNames ID to the geocoder. It needs no listener location.

Show linked attribution near weather and place results, including
[Open-Meteo](https://open-meteo.com/) and [GeoNames](https://www.geonames.org/).
These builds use the public endpoints. Check the [Open-Meteo terms](https://open-meteo.com/en/terms)
before commercial distribution. Review the Play listing and data disclosures
when shipping optional coarse location. The website privacy text covers
the new requests.

## Discover

Open **Discover → Explore** in the app (`ExploreView.tsx`) or use the
map and universe tiles in TV Discover (`tv/TvExplore.tsx`). The browser
player has **Library → Explore** at `/player/explore` and
`/player/explore/universe`. The native app gets its data from
`useListeningApi(scope, connected)?.discovery` in `TonearmApp.tsx`.
The same typed client in `discovery.ts` serves server and device music.
Keep the scope with any selection. Device IDs stay negative. Resolve IDs
through that library's usual track fetch before calling `onPlay`. The two
views filter out unavailable tracks and excluded folders. No map tiles,
browser location or external services are needed to open either view.

The signed-in browser client in `ui/packages/admin/src/player/client.ts`
has `player.api.library.musicMap(query)` and `player.api.library.universe(query)`.
These read-only operations use the existing player cookie and context under
`/api/v1/player/discovery/`. Resolve tracks with `player.api.library.track(id)`.
Origin corrections and online lookups stay in the separate admin session.

### Music map

```ts
const page = await api.map({ q: "", limit: 200, offset: 0 });
const unmapped = await api.map({ unknownOnly: true });
const selection = await api.map({ artistId: point.artistId });
```

- `POST /api/v1/discovery/map` needs read access. `{}` is valid.
  Limit 1–500, default 200. Search matches artist or saved location.
  `total` and `unknown` describe the filtered result across all pages.
  Increment offset by the page length. Types live in
  `ui/packages/design/src/types/exploration.ts`.
- Plot `items[].origin` only when present. Keep an accessible list for
  every artist, including **Unmapped**. Cluster identical coordinates.
  Show artist, track count, artwork and source. Play a sample using
  `trackId`, or up to 500 eligible songs in album order with
  `selection.trackIds`. Treat source text as text, not markup.
- `personId` and `beginArea` can link back to a known credit. An artist's
  general `areaHint` and `countryHint` are clues for review. A current base
  or a release's country does not establish an origin. Ambiguous identities
  stay unlinked. Device libraries support manual edits via `api.setOrigin`.
  Only admins can edit server origins.
- On a phone, use a selected-artist sheet with Play, View artist and the
  source. For TV, let D-pad navigation move through the list and highlight
  the selected location. An unmapped library still has playable rows.

### Admin → Folders & scans → Artist origins

`ui/packages/admin/src/pages/ArtistOrigins.tsx` appears below People in
`Scans.tsx`. It uses `api.musicMap` from `ui/packages/admin/src/api.ts`.
Admins can enter coordinates and a source without enabling online lookup.

With **Online metadata → MusicBrainz** enabled there are three ways to place artists.

1. **Place → Look up** previews one artist. Selecting a match fills the
   source, place and coordinates where available. Expand **Choose a place**
   for alternatives. An associated area is marked for review when there is no
   documented birthplace or formation area. Only **Save place** writes this draft.
2. **Place artists automatically** starts one pass over the whole eligible
   library, independent of the current list filter. Existing pins, manually
   removed pins, excluded folders, ignored identities, conflicting tagged
   identities and placeholder artists are skipped. A removed pin can be
   restored by placing the artist manually.
3. **Place new artists after scans** is off by default. A completed scan
   checks newly eligible artists, changed identities and unfinished or failed
   work. It skips unchanged review cases. Run a one-off pass to revisit those.

The server checks confirmed People decisions and artist tags first. For
untagged music, automatic placement requires a single exact name with a
score of 100 in a complete search result. It never writes a People match.
Placement requires a begin area. The service uses a unique exact place
with a compatible country, or checks the area's linked GeoNames IDs
against [Open-Meteo's geocoder](https://open-meteo.com/en/docs/geocoding-api).
General areas, release countries and popularity alone cannot place an artist.
A source links back to MusicBrainz. Review remaining artists under **Not on the map**.

Closing admin or restarting the server preserves queued work. **Stop placement**
stops the current pass. Turning off automatic scans stops scan-initiated work.
Disabling MusicBrainz also stops active placement and clears the scan opt-in.
A manual edit or removal made during lookup wins. The server rechecks identity
and folder eligibility before publishing. Requests share the existing
[MusicBrainz rate limit](https://musicbrainz.org/doc/MusicBrainz_API/Rate_Limiting)
with album enrichment. Brief failures retry with backoff. Longer outages
pause the queue and show the next retry time. Temporary results stay in
a bounded server memory cache for up to six hours.

Admin controls use GET and POST on `/api/v1/discovery/origin/placement`.
Both return the run state, scan preference, counts and retry information.
`retryAt` uses Unix seconds. A second concurrent start returns 409.

```ts
await api.originStatus();
await api.controlOrigins({ action: "start" });
await api.controlOrigins({ action: "afterScans", enabled: true });
await api.controlOrigins({ action: "stop" });
```

Per-artist preview and correction stay separate.

```ts
const preview = await api.lookupOrigin({ artistId, online: true });
const details = await api.lookupOrigin({ artistId, online: true, musicBrainzId: candidate.id });
const alternatives = await api.lookupOrigin({ artistId, online: true, place: "Vienna" });
await api.setOrigin({ artistId, artist, origin: { label, latitude, longitude, source } });
await api.setOrigin({ artistId, artist, origin: null }); // Separate reset action
```

- `POST /api/v1/discovery/origin/lookup` is admin only and requires both
  server MusicBrainz enrichment and explicit `online: true`. Run on request,
  never as a side effect of viewing a list. A known ID or single exact match
  can return `selected` directly. Otherwise present `candidates` with
  disambiguation and artist links. The first of `places` pre-fills the draft.
  Treat `certain: false` as a suggestion. Show `warning` when verification
  failed. A place override (2–128 characters) queries only the geocoder.
  Empty results leave manual entry available. Preview does not save a pin
  or change the People identity.
- `PUT /api/v1/discovery/origin` requires admin on the server. Send the exact
  original `artistId` and `artist` name to guard against stale IDs. Require a
  label and a source (1–192 characters each), latitude −90 to 90 and
  longitude −180 to 180. Save only after review. Explicit null clears the
  correction. Success returns 204. Refetch the list and update the unknown
  count. Saved server pins are visible to all readers of that library.

### Music universe

```ts
const overview = await api.universe({ seed: 7, limit: 96 });
const nearby = await api.universe({ trackId, limit: 48 });
```

`POST /api/v1/discovery/universe` needs read access. Returns
`{coverage: {total, analysed}, focus, nodes, edges}`. A stable unsigned 32-bit
seed gives a repeatable overview. Use 1–256 points, default 96. Focusing on a
track finds the closest matches across the analysed library using Phase 21's
tempo, key, energy, rhythm and timbre scoring. An unavailable or unanalysed
focus can return 404. Reset to the overview in that case.

Each node includes `trackId`, title, artist and album IDs, artist name,
`artworkId`, profile and stable `x,y,z` in [−1, 1]. X is energy and rhythm,
Y is brightness relative to bass, Z is tonal and midrange content. Use depth
for size or opacity in 2D. Each node nominates its three nearest displayed
neighbours. Undirected edges are deduplicated and link **track IDs** via
`{from, to, distance}`. Lower distances mean closer matches. Use the edges
for similarity and the coordinates for placement. Allow refocus, play and
a list alternative. Show analysis coverage, with an empty state while no
profiles exist. Avoid querying again on each animation frame.

## Now Playing → Visualizer

`visualizer/Visualizer.tsx` and `visualizer/temporary.tsx` in
`@tonearm/design` handle temporary styles without changing the saved
regular style. The app and detached visualizer supply the playback clock
and cover. The same visibility and reduced motion controls apply.

### Vinyl

Use a canvas with `drawVinyl(ctx, width, height, sleeve, clock, colors)`.
Pass a decoded cover or null and `{base, art, text, muted, line}` as CSS
colours. The clock is `{positionMs, durationMs, playing, reducedMotion?,
lowPower?}`. Smooth position between transport updates only while playing.
`vinylPose(clock)` returns `{progress, radians, armRadians, animate}`.
Rotation is 33⅓ rpm and the arm follows track progress. Draw on seek,
artwork or size changes. Only request animation frames when `animate`
is true. Low power simplifies grooves and holds the platter still.
No PCM subscription is needed, including for clock-only remote displays.

### Spatial

Subscribe through the existing visualizer hub while the picker or display
is visible. Keep the last ordinary style as the fallback.

```ts
const close = source.subscribe(["spatial"], reducedMotion ? 4 : 30, (frame) => {
  const style = spatialStyle(wantSpatial, previousRegularStyle, frame);
  if (style === "spatial" && frame.spatial) {
    drawSpeakers(spatialChannels(frame.spatial));
  }
});
// Call close() on hide or unmount.
```

Show Spatial only for valid `frame.spatial`. On loss of measurements,
clear the temporary choice and render the previous regular style. Never
infer surround from a file label, an HDMI device or its maximum capability.
The payload is `{layout: "5.1" | "7.1", speakers, rms, peak}`. Order is
FL, FR, FC, LFE, BL, BR with SL, SR added on 7.1. The helper supplies
clockwise angles and levels in dBFS. Display LFE separately (null angle).
Use the **Tonearm output** label. This measures a roughly 50 ms window of
accepted PCM after routing and downmix, aligned with reported buffer delay,
before any receiver decoding. It cannot verify physical speakers. No
spatial data on stereo, DSD/DoP, ordinary casts or unmeasured routes.

### Aurora experiment

Enable **Try the Aurora visualizer** in **Settings → Playback → Now Playing
controls** on desktop. Keep the existing cover fallback. Use
`createAurora(canvas)` on a separate WebGL2 canvas. If null, skip it.
Use the hub with `["glow", "spectrogram"]` and call
`effect.draw(positionMs / 1000, frame, options)`. Set `base` and `tint`
to RGB triples in [0, 1], `intensity` to 0–1, `speed` to 0–2. Draw a single
frame with `reducedMotion: true` and no subscription for a still. Fall back
if draw returns false. Call `effect.dispose()` and unsubscribe on exit.

A local headless Chromium check at 960×540 used ANGLE SwiftShader. Two
140-frame runs with pixel readback gave median 16.7 ms and p95 17.2 ms
between frames including display pacing. The image reacted to levels and
held still with reduced motion. CPU package power measured via RAPL rose
from 42.3 to 60.3 W and 47.5 to 69.9 W. These short software-rendered
samples include other processes. They cannot predict mobile battery use
or GPU render time.

The existing software FFmpeg HD ambient video test took 8.23 and 8.39 s
alone, 8.52 and 8.93 s with the browser running Aurora on the same host.
This measures contention over the whole test, including real PCM glow and
visualizer segments. No shader runs in the server video pipeline. Before
expanding the experiment, measure frame and encode times separately on
real hardware and check for receiver buffering. See the
[manual checks](testing/manual-checklist.md#phase-28-soundscapes-and-visuals).
