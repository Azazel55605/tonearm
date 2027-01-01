# Soundscapes

See the [Phase 28 handoff](phase-28.md) for timelines, weather and spatial metering.

## Try a scene

On desktop or a phone, open **Ambient sound → Sounds → Soundscapes**.
Select one of 16 combinations to play it. Use its sliders button to open
the layers in the mixer. Try **Night train** for movement behind you,
**Snowed in** for shelter from a storm or **Hidden chamber** for reflections.
The All category includes the combinations, and search matches both their
names and the sounds inside them. Save a copy to keep your adjustments.

- **Weather outside**, above the sounds, follows the real weather where you are
  or in a town you choose. Rain, wind, thunder and snow come and go with the
  forecast, birds start at dawn and crickets take over on warm nights. Leave it
  on all day. Choose **Outside** or **By the window**.
- Expand **Room and motion** to choose a speaker layout, the acoustic space,
  reverb, evolution and cycle length. Evolution slowly brings different
  layers forward. The cycle sets the approximate pace. The levels and
  motion vary without looping a recording.
- Open a sound's settings and expand **Position**. Drag the point, or use
  Direction and Distance. Motion sweeps that sound around its starting
  angle. Binaural beats remain on the front left and right, outside the
  room effect. Use headphones for those.
- Start a local scene and turn on **Live preview** to hear edits. Changing
  speaker layout can briefly reopen the device. **Revert** restores the
  queue snapshot. Play again to keep a new snapshot or change quality or
  duration.
- To listen alongside an existing song, expand **Play over music**, set
  **Background level** and choose **Apply mix**. This leaves the queue
  alone. Edit the recipe and choose **Update background** to apply those
  edits. Level changes apply immediately. **Remove background** returns
  music to the original processing path.

On Android TV, **Ambient sound → Soundscapes** includes the combinations
and your saved mixes. Nature, Everyday and Synthetic each have a row for
individual sounds. **Auto surround** starts on. Turn it off to play
the next ambient selection in stereo. TV playback uses the local player,
even when browsing a server library.

## Choosing the speakers

In **Output** on desktop and phones or **Settings → Output** on TV,
choose **Maximum channels for this output**. Auto uses the highest
supported layout up to 7.1. Stereo, 5.1 and 7.1 set a ceiling for that
output. A stereo song stays stereo. A 5.1 song keeps its six channels on
a 7.1 system. On a smaller system, 7.1 music folds each side and rear
pair together for 5.1 or folds all eight into stereo. Signal Path
identifies the active format and any downmix.

New ambient sounds, combinations and empty mixes start on Auto. The
renderer places each source directly in the negotiated layout. A centred
single sound gets short, different reflections on the rear and side
speakers. Positioning a layer steers its direct sound between neighbouring
speakers. The LFE channel uses a 100 Hz low-pass filter. Room reverb adds
a separate tail. A dry, positioned sound can leave some speakers silent.
A solo binaural beat stays stereo.

On a stereo output, such as headphones or a phone's speaker, an Auto or
surround sound renders all its channels and folds them into two. A sound
made on the device and the same sound streamed from a server therefore
match, including the short reflections. Signal Path shows the downmix.
Choose Stereo as the sound's speaker layout for the direct two-channel
mix, which is drier. Both play at about the same loudness.

- **Google TV and Android** use 7.1 PCM when the route offers it, then
  5.1 PCM with rear or side surrounds. On Android TV 13 or later, if
  the HDMI chain accepts stereo PCM and advertises direct AC-3 5.1, the
  Auto and Hi-Res drivers can encode the final six-channel mix on the TV.
  The playback line reads **Modified · AC-3 5.1 · 48 kHz**. AC-3 uses
  lossy compression at 640 kbps and additional CPU. Its limit is 5.1.
  Use the TV app for HDMI playback. Casting to its Chromecast receiver
  uses the stereo route.
- **Desktop** supports six- and eight-channel playback endpoints.
  PipeWire uses the selected sink's playback ports and labels the stream.
  ALSA uses the hardware channel map when available. WASAPI requests the
  surround speaker mask and checks the shared mix channel count. Verify
  the physical outputs with an isolated channel test.
- **Virtual surround headphones** can use a virtualizer's 5.1 or 7.1
  input. Enable virtualization there. Ordinary headphones get the full
  scene folded into stereo, with pan, distance, movement and reflections.
- **UPnP** uses the receiver's explicit WAV channel support for ambient
  playback and keeps the requested duration within one WAV. Set the
  channel ceiling in the receiver details for direct casting, or in the
  server admin for a shared receiver. The next loaded track uses the
  new setting. Generic WAV capability, Sonos, Chromecast and Listening
  Room or Visualizer video use stereo for ambient playback.

The 7.1 PCM order is front left, front right, centre, LFE, back left,
back right, side left, side right. Tonearm handles channel-based audio.
[Dolby Atmos](https://professional.dolby.com/product/dolby-atmos-content-creation/dolby-atmos-renderer/)
uses positional metadata that this pipeline does not preserve or author.

## Recipe and bridge

Both `ambient_get` and `GET /api/v1/providers/ambient/catalogue` return
`soundscapes`, a list of editable `{name, mix}` presets alongside the 34
individual sounds. The server browse list includes all 50 choices.
The optional `settings.scene` extends the existing [v2 recipe](ambient-v2.md).
For example, send this preset to `ambient_track` as `{preset}` or directly
as the body of `POST /api/v1/providers/ambient/mix`.

```json
{
  "name": "Waves behind the window",
  "mix": {
    "rain": 45,
    "ocean": 35,
    "minutes": 60,
    "settings": {
      "rain": { "surface": "window" },
      "scene": {
        "layout": "surround51",
        "room": "studio",
        "reverb": 22,
        "evolution": 50,
        "period": 90,
        "positions": {
          "rain": { "azimuth": -35, "distance": 8 },
          "ocean": { "azimuth": 135, "distance": 35, "motion": 30 }
        }
      }
    }
  }
}
```

| Scene field | Default | Accepted values |
| --- | --- | --- |
| `layout` | `stereo` when omitted | `auto`, `stereo`, `surround51`, `surround71` |
| `room` | `dry` | `dry`, `studio`, `hall`, `cavern` |
| `reverb` | 30 | 0–100, ignored in a dry room |
| `evolution` | 0 | 0–100 |
| `period` | 120 | 15–600 seconds |
| `positions` | empty | Sound IDs from the catalogue |
| `positions[id].azimuth` | 0 | −180 to 180 degrees, front at zero, positive to the right |
| `positions[id].distance` | 0 | 0–100, from near to far |
| `positions[id].motion` | 0 | 0–100, up to 100 degrees either way |

Use whole numbers. Leave `binaural` at its default position. A neutral
scene is omitted from saved recipes. Existing mixes keep their stereo
rendering. Seeds, motion and finite room tails are reproducible at the
same playback position, including after a byte-range seek.

`ambient_inspect({mix})` includes the requested `channels` and estimates
the full server stream size at that layout. At 48 kHz / 16-bit, 5.1 uses
4,608 kbps or about 2.07 GB per hour. 7.1 uses 6,144 kbps or about
2.76 GB per hour. Local playback generates samples as needed. The server
uses WAVEFORMATEXTENSIBLE with masks `0x3f` for 5.1 and `0x63f` for 7.1,
and seekable CAF with the channel layout for larger streams.

`sound_get` and `sound_set` use the same layout values in
`store.outputs[outputId].channels`, with Auto as the default. For direct
UPnP, the output ID is `direct:<device id>`. The server stores
`audio.maxChannels` as 2, 6, 8 or null for Auto on shared UPnP receivers.

### Music background

`ambient_overlay_get()` returns `{mix, level}`. Use
`ambient_overlay_set({mix, level})` with the recipe or `null` to remove it.
Both commands return the session setting. It starts off with a suggested
level of 20. The level is relative to the music, from 0 to 100. At 100
the two sources have equal gain, with fixed headroom. There is no
peak-triggered ducking.

The overlay follows the local PCM player's clock, pauses with the music
and continues between tracks. It follows the music's output rate and
speaker layout. Stereo tracks keep stereo output. The scene duration
does not stop an overlay. It waits during ambient tracks and DSD/DoP and
is never sent to a casting receiver. An active background adds a processing
step in Signal Path. At zero or off, after a short ramp, the overlay
leaves the music samples untouched.

See [manual checks](testing/manual-checklist.md#soundscapes-and-surround).
