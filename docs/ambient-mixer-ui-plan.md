# Ambient sound mixer redesign

**Implementation plan for the shared desktop and Android UI**

The [shared mixer](../apps/tonearm-app/src/Ambient.tsx) now supports all 34
sounds. This document records the implementation plan. Track outstanding
device checks in the [manual checklist](testing/manual-checklist.md#expanded-ambient-sounds).

## Proposed interaction

Make **Your mix** the main surface. Show only sounds the listener has added,
including muted ones. Keep a single **Add sound** action visible. It opens
a searchable catalogue with Nature, Everyday and Synthetic filters. Each
result shows the sound's artwork, name and Add. A sound already in the mix
gets **Edit** instead. Adding does not start playback.

| Surface | Desktop or wide tablet | Phone |
| --- | --- | --- |
| Your mix | Blended cover, name and active rows on the left. A right pane shows the picker or the selected sound. | Cover, name, compact rows and Add sound in a single column. |
| Add sound | Search and category filters above a scrollable grid in the right pane. | Full-height sheet with search and category filters. Close after Add and focus the new row. |
| Edit one sound | Replace the picker in the right pane. Back restores its search and scroll position. | Reuse the layer sheet. Back returns to the mix without losing edits. |
| Saved mixes | One Saved button opens the device list. Save as accepts a new name. | The same actions in a sheet. Keep deletion confirmation. |
| Playback | Keep Play, live preview, Revert and the current output visible. Put duration, quality and seed in a compact options section. | Keep Play above the tab bar. Put duration, quality, variation and sleep timer in a separate expandable section. |

Each row needs a label, level, mute toggle, settings and remove. Retain the
last positive level while muted. Remove drops the sound from the draft.
An empty draft shows Add sound and disables Play and Save. On first entry
without a draft, keep the current starter or show the empty state. A supplied
queue item always takes precedence. Render **only the selected sound's**
three preset buttons. Reserve the existing saved list for user mixes.

An example editing session on a phone takes four actions. Add Fireplace,
add Forest, open Forest and select Dawn chorus. Keep the two levels visible
when returning from the sheet. Adjusting the forest must leave the fire,
duration, quality and variation intact.

## 1. Connect the catalogue and preserve existing recipes

- [ ] Extend [bridge.ts](../apps/tonearm-app/src/bridge.ts) with the types
      below. Reuse the existing `ambient.get()` call. It works offline and
      when the user has never connected a server.
- [ ] Keep `builtins`, `layerPresets` and `defaults` for the six original
      layers. Combine them with `sounds` for the picker. Each of the 28 new
      entries includes defaults, controls and three single-layer presets.
- [ ] Use the stable ID as the key. Localize the display name independently.
      Search the name and the preset names. Do not fetch a playable track
      merely to populate the picker.
- [ ] Use the existing `Control` type from
      [ambientMix.ts](../apps/tonearm-app/src/ambientMix.ts) in a shared
      types module or a type-only import. The descriptors work directly
      with `Controls` in [Ambient.tsx](../apps/tonearm-app/src/Ambient.tsx).

```ts
type Category = "nature" | "everyday" | "synthetic"
type SoundValues = { level: number } & Record<string, number | string>
type ExtraLayers = Record<string, Partial<SoundValues>>
interface SoundDefinition {
  id: string
  name: string
  category: Category
  headphones: boolean
  defaults: SoundValues
  controls: Control[]
  presets: { name: string, values: SoundValues }[]
}

// Add to AmbientCatalogue
//   sounds?: SoundDefinition[]
// Add to AmbientSettings (version remains 2)
//   layers?: ExtraLayers
// Add to AmbientInspection
//   activeLayers?: number
//   totalLevel?: number
//   headphonesRecommended?: boolean
```

`sounds` is absent on older native builds. Fall back to the original six.
Amount controls supply `kind: "amount"`, `key`, `label`, `min`, `max` and
`unit`. Values are integers. Choice controls supply `kind: "choice"` and
`options` as pairs of wire value and display label. Keep the wire value
as a string, including the Vinyl speed values `"33"`, `"45"` and `"78"`.
The shared level slider is separate from the controls.

| Filter | Existing layers | Additional IDs |
| --- | --- | --- |
| Nature | `ocean`, `rain`, `wind` | `fireplace`, `forest`, `river`, `waterfall`, `thunderstorm`, `summerNight`, `snowstorm`, `mountain`, `underwater`, `cave` |
| Everyday | None | `coffeeShop`, `train`, `airplane`, `car`, `city`, `library`, `fan`, `cabin`, `vinyl`, `spaceship` |
| Synthetic | `white`, `pink`, `brown` | `green`, `blue`, `violet`, `binaural`, `drone`, `bowls`, `chimes`, `space` |

The generator, field definitions and single-layer presets live in
[the Rust catalogue](../crates/tonearm-core/src/ambient/catalogue.rs).
Use that metadata for ranges and defaults instead of copying the values
into TypeScript. Wildlife calls and distant voices are synthesized.

## 2. Adapt the draft and editing helpers

The original six levels stay at the root of `AmbientMix`. Their detailed
settings stay at `settings.ocean` and equivalent keys. Each additional
sound lives entirely at `settings.layers[id]`, including its level. An
absent key omits the sound. An empty object opts into its defaults. A zero
level keeps the controls and mutes it. Omit the layers map when empty.

```json
{
  "name": "Evening outdoors",
  "mix": {
    "minutes": 45,
    "wind": 15,
    "settings": {
      "version": 2,
      "quality": "auto",
      "seed": 37,
      "wind": { "gustStrength": 22 },
      "layers": {
        "fireplace": { "level": 55, "wood": "birch", "crackle": 52 },
        "forest": { "level": 30, "time": "dusk", "birds": 18 }
      }
    }
  }
}
```

- [ ] In `ambientMix.ts` keep the six-key `LAYERS` list for the old wire
      format. Add an adapter for the picker and a single list of selected
      rows. Treat the full set of possible choices separately from that list.
- [ ] Extend `complete` to merge `definition.defaults` with the supplied
      values for **present** extra keys only. Keep unrecognized keys during
      round trips and show a notice if an older app cannot edit a layer.
- [ ] Include every selected level in the total, silent check, cover weights
      and level normalization hint. A fireplace alone must be playable.
      Keep sending the chosen levels. The generator scales sums above 100.
- [ ] Update `mixOf`, `sameMix`, `choose`, `initial`, preset selection
      and reset together. Treat an absent map and an empty map as equivalent.
      Compare completed settings so omitted defaults and key order do not
      change the selected state.
- [ ] Apply a preset or Reset to one layer at a time. Preserve its level,
      including zero, and retain every other layer. Restore the last level
      on unmute, falling back to the definition's level after a restart.
- [ ] Reuse `newSeed` for New variation. It changes event timing and texture.
      Binaural frequencies stay fixed. Preserve the seed through Play and Save.

```ts
const current = settings.layers?.[definition.id]
const values = { ...definition.defaults, ...current }
const updated = {
  ...settings,
  layers: {
    ...settings.layers,
    [definition.id]: { ...selectedPreset.values, level: values.level },
  },
}
```

## 3. Reuse playback, preview and storage

| Action | Call or existing hook |
| --- | --- |
| Estimate quality and power | `ambient.inspect(mix)` via `useInspection`. Keep the existing debounce and stale-result guard. |
| Play or queue | `ambient.track({name, mix})` then `onPlay([track], 0)` or the existing queue insertion action. |
| Edit during local playback | `usePreview` already throttles `ambient.preview(id, mix)`. Pass the entire valid draft. Revert sends `ambient.preview(id, null)`. |
| Save or delete | `ambient.save({name, mix})` or `ambient.remove(name)`. Replace only `catalogue.saved` in the result. |
| Direct receiver | Pass the negative local track to the current casting flow. It serves a seekable WAV. |
| Shared receiver or Connect | Keep `useCastPlayer.forTarget`. It calls `providerApi.hostMix({name, mix})` and substitutes a positive server ID. |

- [ ] Keep the existing two entry points in
      [TonearmApp.tsx](../apps/tonearm-app/src/TonearmApp.tsx). Bind preview
      to the active local ID. Cancelling a sheet edit should restore the
      previous draft. Revert restores the original queued recipe.
- [ ] Do not send silent drafts. When all layers are muted, pause or revert
      the local preview and display the empty-mix hint. Avoid creating queue
      snapshots or calling the server on slider movements.
- [ ] Preview edits crossfade over 90 ms. Duration, quality and cast changes
      take effect on Play. Keep the current resource warning before Play.
      When `headphonesRecommended` is true, show “Use headphones to hear
      separate tones in each ear.” Keep the receiver selectable.
- [ ] Display the requested quality in the editor. Show the negotiated
      format in Signal Path or receiver status. Preserve the existing
      [quality and playback rules](ambient-v2.md#quality-and-resource-use).

### Server and admin

`GET /api/v1/providers/ambient/catalogue` returns `{sounds, soundscapes}` for an enabled
provider with read access. It does not create tracks. The same 28 definitions
are available locally without this request. The existing
`GET /api/v1/providers/ambient/browse?kind=sounds` returns all 34 sounds
and 16 combinations. Search uses `GET /api/v1/providers/ambient/search?q=forest`.
A custom mix uses `POST /api/v1/providers/ambient/mix` with the preset JSON
above and read plus stream access. A hosted track carries its recipe at
`track.provider.ambient`. If a server predates the catalogue, retain local
playback and explain that hosting new sounds needs a server update. Never
silently drop layers.

## 4. Extend the blended artwork

- [ ] In [ambientArt.ts](../apps/tonearm-app/src/ambientArt.ts), use the
      selected rows to compute `ambientWeights`. Ignore muted layers and
      normalize the rest. Preserve every existing tint, spot and pattern for
      the six original sounds. Give each new ID a stable motif so changing
      the seed or a control does not unexpectedly recolour the cover.
- [ ] Use the current `track.ambient ?? track.provider?.ambient` lookup for
      both the artwork and `presetOf`. Keep local-only checks on
      `track.ambient` in queue conversion, history and favourites.
- [ ] Let the existing cover follow a draft as levels change. Use static
      artwork for lists and the mixer. Keep animation in Listening Room,
      respect reduced motion and skip work for hidden surfaces. Avoid
      rendering dozens of full animated SVGs for the picker.

## 5. Acceptance checks

- [ ] Extend `ambientV2.test.tsx` and `phase12.test.tsx` with old and new
      catalogue fixtures. Verify the three filters, search, one row per ID,
      single-layer defaults, mute, removal, reset, presets and save/reopen.
- [ ] Test a new-only mix and a mixed old/new recipe. Check the level total,
      muted controls, cover and unsaved change detection after a round trip.
- [ ] Exercise narrow phones, desktop keyboard navigation, large text and
      Android TV focus where the mixer is exposed. Recover focus after
      closing a sheet. Give every icon-only action a label.
- [ ] Verify on-device behavior with the
      [manual checklist](testing/manual-checklist.md#expanded-ambient-sounds).
      Use the existing token system for layout, colours and motion.

## Soundscapes

The [soundscape controls and recipe](ambient-soundscapes.md) extend this
mixer. The Soundscapes category plays combinations or opens them for
editing. Room and motion and Play over
music expand in the mixer. Each sound's editor includes Position where
applicable. On TV, open Ambient sound to play a scene or change Auto surround.
