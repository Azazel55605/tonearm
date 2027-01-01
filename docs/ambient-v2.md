# Ambient sound mixer UI handoff

The [34-sound mixer](ambient-mixer-ui-plan.md) extends the original six
controls with optional `settings.layers`, a sound picker and preset metadata.
The native app and server accept the same recipe. The device page and
Streaming tab share [AmbientMixer](../apps/tonearm-app/src/Ambient.tsx).
Hosted mixes need the updated server. The [soundscapes guide](ambient-soundscapes.md)
describes the optional `settings.scene`, preset list and music overlay calls.

## Where the controls go

1. **Each layer row** keeps its existing level. Add a settings button that
   opens an inline panel on desktop or a sheet on phones. Put the three
   starter presets for that layer at the top, then the controls below.
   Reset restores only that layer's defaults. Preserve the other layers,
   level, length, seed and output quality.
2. **Below the layers**, add “New variation” to pick a different seed. This
   changes the timing and noise patterns without changing the controls.
   Store the seed with the mix so the same variation plays again.
   A sound without a chosen variation starts differently on each play. The
   app gives it a seed from 1 to 16, which stays with the queued track, so
   casting and seeking keep the same timing. Saving resets it to 0. Seeds
   above 16 are chosen and never change.
3. **Next to length**, add Quality, initially Auto. Show sample rate and
   bit depth only for Custom. Show the inspection warning below Quality
   before starting playback, particularly on Android. Use Signal Path for
   the actual format while playing.
4. **Next to Play**, offer live preview and Revert for a local ambient track
   on this device. Replace the existing unconditional “Press Play again”
   note with contextual help. Casting, length and quality changes still
   require pressing Play again. Keep Save, Delete and the sleep timer.
5. **Now Playing and queue covers** can use the existing blended artwork for
   server mixes too. See [Artwork and casting](#artwork-and-casting).

## Bridge

Extend [bridge.ts](../apps/tonearm-app/src/bridge.ts) alongside the existing
`ambient.get/save/remove/track` methods. These types describe the complete
settings returned by the backend. A recipe with default settings may omit
`settings`. The backend accepts partial settings when writing.

```ts
type AmbientLayer = "white" | "pink" | "brown" | "ocean" | "rain" | "wind"
type Quality = "auto" | "standard" | "high" | "hiRes" | "ultra" | "custom"
type Pcm = { sampleRate: number, bitDepth: number }
type Noise = {
  colour: number | null, lowCutHz: number, highCutHz: number,
  width: number, modulation: number, period: number
}
type AmbientSettings = Pcm & {
  version: 2, quality: Quality, seed: number,
  white: Noise, pink: Noise, brown: Noise,
  ocean: {
    interval: number, duration: number, strength: number, irregularity: number,
    foam: number, undertow: number, distance: number, movement: number
  },
  rain: {
    intensity: number, dropSize: number, variation: number,
    surface: "water" | "leaves" | "window" | "roof" | "pavement",
    droplets: number, drips: number, dripInterval: number,
    distance: number, thunder: number
  },
  wind: {
    strength: number, gustStrength: number, interval: number, duration: number,
    swell: number, turbulence: number, whistling: number, movement: number,
    environment: "open" | "trees" | "mountain" | "buildings"
  }
}
// Add settings?: AmbientSettings to AmbientMix. Keep minutes and the six levels.
// Add ambient?: AmbientMix to ProviderRef and ambientWarning?: string | null to Track.
type AmbientCatalogue = {
  builtins: AmbientPreset[], saved: AmbientPreset[],
  defaults: AmbientSettings,
  layerPresets: Record<AmbientLayer, AmbientPreset[]>,
  rates: number[], bitDepths: number[], qualities: Quality[], mobile: boolean
}
type Inspection = {
  automatic: boolean, mobile: boolean, format: Pcm, warning: string | null,
  server: { format: Pcm, bitrateKbps: number, byteLength: number, container: "wav" | "caf" },
  receiver: Pcm
}

const get = () => invoke<AmbientCatalogue>("ambient_get")
const inspect = (mix: AmbientMix) => invoke<Inspection>("ambient_inspect", { mix })
const preview = (id: number, mix: AmbientMix | null) =>
  invoke<void>("ambient_preview", { id, mix })
```

Keep the existing `ambient_save({preset})`, `ambient_delete({name})` and
`ambient_track({preset})` command payloads. Save and delete return the saved
list only. Preserve all catalogue fields when updating it. The existing bridge
helpers already wrap their arguments. The phone flag currently identifies
Android builds, including TV.

## Mixer state and presets

In `Ambient.tsx`, keep settings in the editor alongside `levels`. Initialize
from `initial?.mix.settings ?? catalogue.defaults` after the catalogue loads.
Do the same in `choose`. Include settings in `mixOf`, so both Play and Save
send them. Compare normalized settings as well as levels and minutes in
`sameMix`. Use a value comparison, since a round trip can omit default settings
or change key order. Preserve settings when a layer is muted.

The six original whole-mix starters remain in `builtins`. `layerPresets`
contains three single-layer starting points for each sound. Use the returned
names and values. For example, applying a rain preset to a blend can look
like this.

```ts
const preset = catalogue.layerPresets.rain[1]
const rain = preset.mix.settings?.rain ?? catalogue.defaults.rain
setSettings(previous => ({ ...previous, rain: { ...rain } }))
// Optionally bring up an inactive layer so the user can hear the change.
setLevels(previous => ({ ...previous, rain: previous.rain || preset.mix.rain || 0 }))
```

| Layer | Starter presets |
| --- | --- |
| White | Soft fan, Air, Quiet room |
| Pink | Warm wash, Soft pulse, Focus |
| Brown | Deep rumble, Cabin, Slow tide |
| Ocean | Gentle shore, Breaking surf, Distant breakers |
| Rain | Drizzle on leaves, Rain on glass, Summer storm |
| Wind | Breeze in trees, Mountain pass, City gusts |

## Control ranges

All numeric controls take whole numbers. Levels and amounts use 0–100.
At least one level must be positive. Each sound has a fixed gain that
brings its starting settings to about -23 LUFS. Combined levels add by
power: when the sum of squared levels passes that of one sound at 100, the
generator turns the whole mix down to match. Rare peaks above three
quarters of full scale are rounded off. Playback fades in over 1.5 seconds
and out over the last 6. A sound behind music has no fade at the end.

Length is 1–360 minutes. Seed is 0–4,294,967,295. Zero is a repeatable
variation. Read initial values from `defaults`.

| Group | Controls and units |
| --- | --- |
| Ocean | `interval` 3–30 s between waves, `duration` 1–15 s per wave. `strength`, `irregularity`, `foam`, `undertow`, `distance`, `movement`. Waves can overlap. |
| Rain | `intensity` for heaviness, `dropSize`, `variation`, `surface`, `distance`. `droplets` controls small impacts. `drips` adds separate, occasional drops with a mean `dripInterval` of 1–60 s. Optional `thunder`. |
| Wind | `strength` for steady wind, `gustStrength`, `interval` 2–60 s, `duration` 1–20 s, `swell` for how gradually each gust rises and falls, `turbulence`, `whistling`, `movement`, `environment`. |
| Each noise layer | `colour` ranges from white at 0 through pink at 50 to brown at 100. Null uses the layer's natural colour. `lowCutHz` and `highCutHz` take 20–20,000 Hz or 0 for Off. When both are on, low cut must be lower. `width` runs from mono to stereo. `modulation` varies the level, with `period` 1–60 s. |

Hide or disable dependent controls when the effect is off, for example
`dripInterval` when `drips` is zero. Retain the last value. Keep the existing
blank name fallback for Play and require a name for Save. Preset names are
trimmed, case-sensitive and up to 64 characters. A device can save 128
presets. The backend rejects invalid fields and unknown settings versions.

## Quality and resource use

| Value | Label | Local source |
| --- | --- | --- |
| `auto` | Auto | Opens at 48 kHz / 24-bit and follows the accepted device format where supported, including on an output change |
| `standard` | Standard | 48 kHz / 16-bit |
| `high` | High | 48 kHz / 24-bit |
| `hiRes` | Hi-Res | 96 kHz / 24-bit |
| `ultra` | Ultra | 192 kHz / 24-bit |
| `custom` | Custom | Use `rates` in Hz and `bitDepths` in bits, from 44.1 to 384 kHz and 16, 24 or 32-bit integer PCM |

Use `ambient_inspect` on a valid draft when the quality or length changes.
No queue entry or server item is created. Show `warning` when present. It
appears for surround, above 48 kHz or above 24 bits. The same text is available as
`track.ambientWarning` after `ambient_track`. An example warning follows.

> Higher quality and surround sound use more processing power and can drain your phone battery faster. Streaming from a server also uses more data.

`format` is the requested local format. Auto reports its opening preference.
Explicit settings change the synthesis rate and precision directly. The
normal engine can still convert for unsupported hardware. A selected rate
does not guarantee DAC, Android mixer or Bluetooth transmission at that rate.

`server` describes a server track streamed to an app. Auto uses 48 kHz /
16-bit there. `byteLength` is the amount for a complete PCM stream, including
the header. Local generation uses no network and saves no rendered audio.
Long streams exceeding the WAV size limit use seekable CAF. For example,
six hours at 384 kHz / 32-bit yields 66.36 GB in stereo or 199.07 GB
in 5.1 or 265.42 GB in 7.1 if streamed in full.

`receiver` estimates a conservative stereo WAV profile without advertised
limits. Direct and hosted receivers negotiate the actual rate and precision
at playback. Chromecast and ordinary Sonos WAV playback use at most
48 kHz / 16-bit with default limits. Configured UPnP receivers can use
higher settings. Six- and eight-channel WAV require explicit receiver support.
Longer sessions can step down to fit a single WAV. Show
the active receiver's `audioOutput` for the negotiated result. Listening Room
and Visualizer video continue to use a 48 kHz source and AAC audio.

## Live preview

Pass the current local track ID and casting state from the two
[TonearmApp.tsx](../apps/tonearm-app/src/TonearmApp.tsx) entry points
(Streaming tab and device page). Offer preview only while editing an
ambient track currently loaded on this device. Bind preview to that ID,
and cancel pending callbacks when the track or target changes.

- While previewing, send valid edits with `preview(id, draft)`. Throttle
  slider updates to about 10–15 calls/s and send the final value on release.
  The engine coalesces changes and blends over 90 ms. It keeps playback
  position, output and sleep timer intact. Seeking retains the preview.
- Send `preview(id, null)` on Revert or when abandoning the editor. Stop any
  trailing slider callback first. A stale ID is ignored by the engine.
- Preview changes levels, layer controls, the seed and scene settings.
  Changing the layout can reopen the output. Length and quality
  take effect on the next Play. Save stores the draft. Pressing Play makes
  a fresh queue snapshot. A preview never alters saved or queued recipes.
- A silent draft fails validation. Keep the previous preview or revert it,
  and use the existing “Turn up at least one layer” hint.
- For a server track, direct receiver, shared receiver or Connect player,
  submit the new recipe on Play. Avoid posting recipes while dragging.

## Artwork and casting

Use `const mix = t.ambient ?? t.provider?.ambient` in `trackArt` and
`presetOf`. Pass the mix to the existing `ambientCover(mix)`. Its six keys
and their relative weights are unchanged. During editing, pass the draft
to the cover if a live visual preview is wanted. The server exposes the
recipe for the app to draw. It does not receive the app's generated SVG.

Keep the local-only checks in `useCastPlayer.forTarget`, history and hearts.
Only `track.ambient` marks a negative local ID. The server track has a
positive ID and stores the recipe under `track.provider.ambient`. It can
remain in favourites and history. Treat all IDs as opaque.

`providerApi.hostMix({name, mix})` continues to call
`POST /api/v1/providers/ambient/mix`. Pass the preset directly as the
HTTP body. The per-user snapshot retains settings and remains playable
after editing or deleting the named device preset. A minimal request follows.

```json
{
  "name": "Rain over the bay",
  "mix": {
    "ocean": 48, "rain": 38, "wind": 14, "minutes": 90,
    "settings": {
      "version": 2, "quality": "hiRes", "seed": 94,
      "ocean": { "interval": 12, "foam": 36 },
      "rain": { "surface": "window", "drips": 48, "dripInterval": 7 },
      "wind": { "swell": 80, "gustStrength": 20 }
    }
  }
}
```

See the [device checklist](testing/manual-checklist.md#ambient-mixer) and
the [Phase 12 provider routes](phase-12-providers.md#ambient-sound).
