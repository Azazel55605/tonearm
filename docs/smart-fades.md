# Smart fades

Smart fades choose when the next track starts. Both tracks play at their
original speed and pitch. The mixer plays the entire outro and intro with an
equal-power overlap. A six-second setting allows up to six seconds of overlap.

## Where to find the controls

| Where music plays | Where to change the fade |
| --- | --- |
| Desktop, phone or a direct cast | In **Settings → Playback**, turn on **Crossfade between tracks**. Select **Smart fades** to match the rhythm. |
| Android TV | In **Settings → Crossfade between tracks**, choose **Off**, **Fixed** or **Smart**. Adjust the length with Left and Right on the remote. |
| Shared Chromecast, UPnP or Sonos receiver | In server admin, open **Cast receivers → Audio settings** for the receiver and choose **Save audio settings**. For grouped Sonos speakers, use the coordinator. |
| Sendspin group or paired browser | Open the group's controls in the app or admin. One setting covers every member, including a player in a group of one. |

With **Smart fades** on, the slider sets **Maximum overlap**. When the
rhythm is uncertain, Tonearm uses the selected length. With smart fades
off, **Crossfade length** sets a fixed overlap. Switching crossfade off
preserves the previous length and mode.

## Settings reference

The app, shared receiver and group settings use `Crossfade` from
`@tonearm/design`.

| Choice | Value |
| --- | --- |
| Off, the default | `{ enabled: false, seconds: 6 }` |
| Fixed | `{ enabled: true, seconds: 6, smart: false }` |
| Smart | `{ enabled: true, seconds: 6, smart: true }` |

`seconds` is a whole number from 1 to 15. Treat missing `smart` as false.
Older saved settings retain their fixed length. The returned object may
omit `smart` when false.

### Desktop, phone and Android TV

- [CrossfadeSetting](../ui/packages/design/src/components/CrossfadeSetting.tsx)
  supplies the shared controls. [CrossfadeSection](../apps/tonearm-app/src/SoundSettings.tsx)
  saves the whole object. [TvSettings](../apps/tonearm-app/src/tv/TvSettings.tsx)
  queues changes to the sound store so consecutive remote presses preserve
  other output settings.
- Use the existing [sound bridge](../apps/tonearm-app/src/bridge.ts).
  `sound.get()` returns a view with `store.crossfade`. For a standalone
  control, read the current store and call
  `await sound.set({ ...store, crossfade: next }, true)`. Avoid replacing
  other sound settings. The native calls are `sound_get` and
  `sound_set({ store, save: true })`. Listen through `sound.onChange`.
- This preference is local to the playing app. It covers its native outputs
  and direct casts. A remote Tonearm Connect player uses its own preference.
  A synchronized room follower follows the leader's track changes.
- Analyzing device files or downloads can use extra battery on the first
  play. Measurements run outside the audio thread.

### Shared Chromecast, UPnP and Sonos

The [receiver editor](../ui/packages/admin/src/pages/CastDevices.tsx) saves
crossfade and normalization independently. Settings belong to the saved
numeric receiver ID and apply to everyone controlling it.

| Admin client | HTTP under `/api/v1` | Access |
| --- | --- | --- |
| `api.castCrossfade(id)` | `GET /cast/devices/{id}/crossfade` | Stream |
| `api.setCastCrossfade(id, next)` | `PUT /cast/devices/{id}/crossfade` with the whole `Crossfade` | Admin |

Both return the stored `Crossfade`. A length outside 1–15 returns 400.
Failed saves keep the draft available for retry. An existing stream keeps
its original timing. Start a new queue to test a change.

The saved preference applies to audio-only playback. Video continues with
individual track changes. The server never changes display mode to get a fade.
Auto and WAV can mix on a compatible receiver. Forced original or compressed
formats keep their normal playback.

### Sendspin groups and browser players

The app and admin share [SendspinGroupPanel](../ui/packages/design/src/components/Sendspin.tsx).
It reads `group.players[0]?.crossfade` and hides the control on older
servers without this field. The panel saves changes using the group ID.

```ts
await change({ type: "crossfade", groupId: group.id, crossfade: next });
```

This uses `sendspin.change` in the app or `api.sendspin.change` in admin.
The signed-in owner can change a group via `POST /api/v1/sendspin` with
that body. Refresh the directory after the empty JSON response. Joining
inherits the destination preference. Separating a player gives it an
independent group with fades off.

Edits save after 600 ms without a change. Changing the active group setting
can restart its buffered audio at the current position. If any online player
reports `fallback: true`, basic browser playback uses normal
track changes for the whole group. Timed browsers and Sendspin players
share one PCM stream. The kiosk needs no new controls.

### Now Playing, Signal Path and track details

- Native Signal Path reports **Smart fade** with duration, beat or downbeat
  alignment and confidence while mixing. An ordinary fallback explains that
  reliable alignment was unavailable. Existing rendering can display both.
- [useCastPlayer](../apps/tonearm-app/src/useCastPlayer.ts) exposes
  `route.transition` and supplies the receiver Signal Path data. Sendspin
  supplies its own Signal Path through Connect. A badge is optional.
- `Snapshot.transition` is omitted when there is no active or upcoming
  join. `{ id, durationMs, overlapMs, smart }` describes the incoming track.
  It is active when `queue[index] === id && positionMs < overlapMs`.
  Otherwise it describes the next join. `smart: false` means fixed,
  including a fallback. Use the current track's `audioOutput.normalization`
  for its gain. Never subtract the overlap from `positionMs` or locally
  advance the queue. The native/server clock already accounts for it.
- Optional details can read `useAnalysis(id)` or `trackAnalysis(id)`.
  Positive IDs use `GET /api/v1/tracks/{id}/analysis` with a downloaded
  cache fallback. Negative IDs use `local_get` with `tracks/{id}/analysis`.
  Handle `pending`, `unavailable`, and `ready` without `smartFade`. A cache
  miss on a device never starts decoding from the details screen. Local
  results can have an empty waveform.
- A ready `smartFade` has `durationMs`, `intro` and `outro`. See
  [FadeEdge](../ui/packages/design/src/types/player.ts). Times in
  `startMs`, `endMs`, `beatsMs`, `downbeatsMs` and `boundaryMs` are relative
  to the track, including a CUE cut. The boundary marks the end of a quiet
  intro or the start of a quiet outro. `bpm` and `key` may be null.
  `beatConfidence`, `downbeatConfidence` and `keyConfidence` range from 0 to 1.
  `energy` is a series of 100 ms RMS measurements starting at `startMs`,
  with 0–255 representing −60 to 0 dBFS. The middle of a long track
  has no measured beat grid.

## Playback behavior

The server analysis worker measures up to 32 seconds at each end of a
track. On upgrade it fills in missing grids in the background while keeping
existing waveform, loudness and album results available. File and CUE
revisions invalidate old results. Device analyses are cached in the device
catalog and downloaded copies have account-scoped sidecars.

The planner compares each outgoing beat with possible incoming beats.
It favors aligned downbeats, compatible keys and quieter passages, and
rejects excessive drift. There is no tempo stretching, pitch shifting or
silence removal. Missing, late or uncertain analysis uses the configured
fixed fade on eligible pairs. Native playback needs the next decoder ready.
A first direct cast of device music can use fixed fades while preparing
measurements for the next play.

| Situation | Playback |
| --- | --- |
| Same known album, Repeat One, unknown lengths, either track shorter than twice the maximum, DSD/DoP or incompatible PCM formats | Ordinary track change |
| Native end-of-track or end-of-album timer | The requested stop point takes priority |
| Shared or direct video | Ordinary video with individual track changes |
| Provider radio, live streams, generated soundscapes and external provider tracks on receivers | Ordinary delivery |
| Compatible audio-only receiver | One seekable stereo PCM WAV, 16-bit at 48 kHz or 44.1 kHz |
| Timed Sendspin group | One sequence of 48 kHz stereo PCM blocks with continuous timestamps |
| Unsupported receiver format, multichannel cast source, or rejected mixed startup | Individual resources with the existing receiver negotiation |

Native playback starts the next logical track at fade-in. Controllers see
the incoming title, track-relative position and normal queue index. A
physical receiver's own display may keep the generic title **Tonearm mix**
for the single URI. Polling granularity can delay a controller's update.
Receiver sleep timers observe the logical change, so they can pause at
fade-in before the entire outgoing tail has played.

## Delivery and limits

The server mixes server-library tracks, including for direct app relays.
A direct app can also mix local files and saved downloads offline. Gains
are applied to each source before the equal-power mix. Server delivery
requires FFmpeg. Each run contains up to 32 consecutive tracks and up to
six hours, with at most two active decoders per reader. A protected
boundary, a change of source or the run limit can require a normal track
change. Repeat All starts a new run at wraparound. Range requests operate on
the final PCM timeline. The server keeps a bounded cache of direct-relay
plans and checks the authenticated owner and first track on every request.
The LAN renderer gets only the scoped media URL.

The native relay calls `POST /api/v1/cast/mixes` and retrieves the result
using `GET` or `HEAD /api/v1/cast/tracks/{id}/audio?mix={key}`. These
are transport calls. The UI continues using the regular queue, seek,
shuffle, repeat and skip commands.

See [manual checks](testing/manual-checklist.md#smart-fades) for the device
and receiver test matrix.
