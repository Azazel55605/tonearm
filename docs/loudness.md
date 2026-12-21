# Loudness normalization

Normalization starts **off**. A gain of zero, missing levels or a bypassed source leaves the audio
path unchanged. Tonearm never rewrites audio files or their tags.

## Where to find the controls

| Playback route | Where to configure it | When a change takes effect |
| --- | --- | --- |
| Desktop or phone, including offline music | Settings → Playback near Crossfade | Immediately, with a short ramp while playing |
| Android TV | Settings → Loudness normalization | Same native player as the phone |
| Android Auto, media controls, background playback | The playing app's settings | Follows that player's engine |
| Tonearm Connect | Settings on the destination player | Follows the destination even when a different device controls it |
| Direct cast, including a device file or download | Settings → Playback on the sending app | The next media load |
| Shared Chromecast, UPnP or Sonos | Server admin → Cast receivers → Audio settings on the saved receiver | The next media load for everyone controlling that receiver |

For a Sonos group, configure the saved coordinator. A cast that already has
a file prepared, including a preloaded next track, keeps its gain for the
life of that file. Reload the track to audition a new cast setting. The
receiver's volume, mute and hardware keys remain independent.

### Shared controls

The apps and admin share `Normalization` and `DEFAULT_NORMALIZATION` from
`@tonearm/design`. Older settings that omit the field use these defaults.

```json
{ "mode": "off", "source": "measured", "targetLufs": -18, "peakProtection": true }
```

- **Mode** uses `off`, `track`, `album` or `auto`. Track levels each song
  separately. Album preserves the relative levels across a release. Auto
  uses album gain when a different adjacent track belongs to the same album
  and shuffle is off. Otherwise it uses track gain.
- **Prefer** uses `measured` or `replayGain`. Within the selected mode the
  other source is the fallback. If both album values are missing, Tonearm
  tries track values. A valid album gain of 0 dB stays at unity.
- **Target loudness** takes integer steps from −23 to −10 LUFS, initially
  −18. A less negative target is louder.
- **Peak protection** starts on. It reserves 1 dB below full scale using
  the highest known peak for the chosen mode. Without a peak it allows
  attenuation only. Positive gain is always limited to 12 dB. This is a fixed
  source gain. Later EQ boosts, overlapping tracks, resampling or lossy
  encoding can still produce higher peaks.

Switching off preserves the other three choices. Changing the level modifies
the samples and can require conversion when casting. Signal Path reports the
gain actually applied.

### Desktop and phone

In [SoundSettings.tsx](../apps/tonearm-app/src/SoundSettings.tsx),
`CrossfadeSection` renders `NormalizationSetting` beside the crossfade controls.
`SoundContext` serializes writes. The target slider previews changes on the
local engine and saves them on release or keyboard completion.
Only a saved change updates direct casting and the device measurement worker.

Measuring the device library uses CPU and battery. `useDevice().loudness` exposes
`{ enabled, running, pending }` through `local_state`. The existing
`local-library-changed` listener refreshes progress. Pending counts tracks
awaiting analysis. The worker can pause while a folder scan runs. It resumes
when scans finish or the app starts again with normalization enabled. It
runs inside the native app process. Android may suspend or terminate that
process. Turning it off keeps the cached results.

### Android TV

[TvSettings.tsx](../apps/tonearm-app/src/tv/TvSettings.tsx) provides remote
control choices in steps of 1 LU. Each change reads the latest store and
preserves its other fields.

```ts
const { store } = await sound.get()
await sound.set({ ...store, normalization: value }, true)
```

These map to `sound_get` and `sound_set({ store, save })`. The app stores
normalization once per installation in `sound.json`, outside `outputs`.

### Shared receivers

In [CastDevices.tsx](../ui/packages/admin/src/pages/CastDevices.tsx), open
**Audio settings** on a saved receiver and choose **Save audio settings**
to apply the changes. The editor loads settings by numeric saved receiver ID
and keeps unsaved edits separate from live status updates.

```ts
const value = await api.castNormalization(id)
const saved = await api.setCastNormalization(id, editedValue)
```

Both use `/api/v1/cast/devices/{id}/normalization`. GET needs stream access.
PUT needs admin access and replaces the whole object. Send all four fields.
Both return the settings object. An out-of-range target returns HTTP 400.
This setting is independent of the display and UPnP format preferences.
A shared controller can show the current gain and direct the user to the
server admin for changes. The controller sends ordinary queue commands.

### Now Playing, Details and diagnostics

- Local and cast Signal Path already show the gain in the **Processing**
  stage. Connect relays the destination's path. Use
  `normalizationSource(player.signalPath)` from [sound.ts](../apps/tonearm-app/src/sound.ts)
  to read `"measured"`, `"replayGain"` or `null` without parsing the summary.
  For the currently playing track, set `TrackDetails`'s `replayGainApplied`
  to true only for `"replayGain"`. For other tracks just describe the tags.
- Receiver session `audioOutput?.normalization` and saved receiver
  `activeAudio?.normalization` contain the same optional object. For example,
  `{ mode: "album", source: "measured", gainMilliDb: -6021, peakLimited: false }`
  means −6.021 dB. Mode here is the effective `track` or `album` decision.
  The object is absent at unity or when bypassed. A missing object does
  not tell you whether the preference is off.
- Library tracks carry `loudness` with nullable `trackLufs`, `trackPeakDb`,
  `albumLufs` and `albumPeakDb`. Peaks are in dBTP. Existing `replayGain`
  values use dB for gains and linear ratios for peaks. The server track
  analysis response also includes `albumLufs` and `albumPeakDb` when ready.
  Use an empty reading for missing values. Zero is valid.
- No new queue calls are required. The compact and full queue payloads both
  carry levels. A server track already queued with missing levels may need
  to be queued again after analysis finishes. Device files and downloads
  also check the local cache when their decoders open. Current audio keeps
  a stable level when a background reading arrives.

## Analysis and playback

The server migration retains earlier track readings and queues a one-time
background pass to collect the data needed for albums. The device database
upgrades to version 8. Its worker measures files one at a time, including
untagged files and individual CUE tracks. Scans invalidate affected levels.
A damaged or unsupported file doesn't block other tracks. An album reading
requires all its tracks to have been analysed. Unidentified files grouped
under the placeholder Unknown album without a release ID use track readings.

The meter uses the [EBU loudness gating method](https://tech.ebu.ch/files/live/sites/tech/files/shared/tech/tech3343v4_0.pdf#page=39).
Each track contributes 400 ms windows at 100 ms intervals. Tonearm caches
counts in 0.1 LU bins above the absolute gate of −70 LUFS. It combines
the energy across tracks and reapplies the relative gate 10 LU below the
initial result. The album peak is the highest track peak. This works
across mixed sample rates. Tagged gains are adjusted from the
[ReplayGain 2.0 reference](https://wiki.hydrogenaudio.org/index.php?title=ReplayGain_2.0_specification)
of −18 LUFS.

The engine scales each PCM source before conversion and crossfade mixing,
then uses the normal output chain and final quantizer. DSD/DoP, generated
ambience and streams without levels play without normalization. A direct
cast of device music or downloads uses a temporary seekable PCM WAV when
gain is needed. A renderer that explicitly rejects WAV can still receive a
compatible original without normalization. Server casts of library music
use FFmpeg for nonzero gain. Use the regular or NVIDIA image. The prepared
audio also feeds video and its audio-only fallback. A seek or a Sonos PCM
retry retains the gain selected when that item was prepared.

## Manual checks

- [ ] Compare Off with previous bit-perfect output on a matching DAC. Enable Track, change the target while playing, then return to Off and check Signal Path.
- [ ] Compare quiet and loud songs from one release. Album should retain the difference. Try Auto with consecutive tracks, then shuffle and a mixed playlist.
- [ ] Compare ReplayGain and measured results, including a quiet file with a high peak. Check the peak-protected indication and a missing-tag fallback.
- [ ] On Android, enable measurement with untagged device files, let the app run in the background, disable, reopen and resume. Check progress, battery use, offline playback and a changed file after rescan.
- [ ] Test crossfades and CUE boundaries on desktop and a multichannel album on Android TV over HDMI. DSD/DoP should show no normalization.
- [ ] Start a direct cast from a phone, including an offline file. Seek, change the target, and reload the track. Verify the receiver volume stays unchanged.
- [ ] Give two saved receivers different settings. Start from one controller and take over from another. Test Sonos, UPnP and Chromecast, including video, seeks and the next preloaded track.
