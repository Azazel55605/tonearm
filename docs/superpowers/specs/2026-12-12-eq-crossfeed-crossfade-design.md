# EQ, crossfeed and crossfade

Tonearm can shape the sound for each output (EQ and crossfeed) and fade between tracks
(crossfade). All of it runs in the Rust engine, so it behaves the same on desktop and Android,
in shared and exclusive modes. When nothing is active, the engine passes samples through
untouched and playback stays bit-perfect.

## Where it runs

```
decoder → rate conversion (if needed) → sound chain → device
                                          ├ to 64-bit float
                                          ├ preamp + EQ bands (biquads)
                                          ├ crossfeed (Bauer / bs2b)
                                          ├ crossfade mix (only during a fade)
                                          └ back to the device format, TPDF dither
```

- Platform effects (Android's equalizer, PipeWire filter chains) are not used: exclusive and
  USB bit-perfect outputs bypass them and the app can't report what they do.
- The chain is inactive when the EQ is flat or bypassed, crossfeed is Off and no fade is running.
  Inactive means the block is handed on unchanged: no float conversion, no dither.
- When any step is active, the Signal Path's Processing stage is **Modified** and its detail names
  each active step, for example
  `EQ: Headphone correction (8 bands, −6.1 dB preamp) · Crossfeed: Medium · Dither to 24-bit`.
- Dither is TPDF at the output's bit depth and only applies to integer outputs. Float outputs get
  no dither.
- If samples clip after processing, the Processing stage adds "Clipped" to its detail. The
  status stays Modified: clipping is shown, not treated as a fault.
- DSD and DoP are never processed. With DSD playing, the chain is skipped and the Sound card
  says "Not applied to DSD".
- Settings changes reach the engine within about 50 ms and apply at the next block, without a gap
  or a click. Filter coefficients change between blocks; the filter state is kept.

## EQ

### Presets

A preset has a name, a preamp in dB, an Auto headroom flag and up to 10 bands. A band is one of
**Peak**, **Low shelf** or **High shelf**, with frequency (20 Hz–20 kHz), gain (−24 to +24 dB)
and Q (0.1–10). Filters follow the RBJ Audio EQ Cookbook.

- **Built-in starters**, read-only: Flat, Bass boost, Treble boost, Loudness, Vocal. Editing one
  asks for a new name (Save as).
- **Your presets**: named, shared by all outputs.
- **Graphic presets** are 10 Peak bands at 31, 62, 125, 250, 500, 1k, 2k, 4k, 8k and 16 kHz with
  Q 1.41. They are an ordinary preset with a `graphic: true` flag, so the parametric editor can
  open them.
- **Auto headroom**, on by default: the effective preamp is the set preamp minus the largest
  boost of the combined curve (measured on a 1/12-octave grid from 20 Hz to 20 kHz), so boosts
  don't clip. The editor shows the effective value.
- **Bypass** keeps the preset selected but turns it off.

### Import and export

- **Import** reads Equalizer APO / AutoEQ text files (`ParametricEQ.txt`): `Preamp: X dB` and
  `Filter N: ON PK|LSC|HSC Fc F Hz Gain G dB Q Q` lines. Disabled filters and unsupported
  types are skipped and listed in a notice ("2 filters were skipped: …"). More than 10 bands is
  an error that says so. The preset takes the file name as its name.
- **Export** writes the same format, so an export imports back to the same preset.
- Import uses the system file picker on desktop and phones. Export saves the file to the
  Downloads folder on desktop and says where; phones open the share sheet. (No new dialog
  dependency is needed for either.)

### Editor

Opens from **Edit** on the Sound card.

- **Desktop**: a Graphic / Parametric switch. Above it, the response curve with a dot per band.
  - Parametric: a band table (type, frequency, gain, Q, remove) and **Add band**. Drag a dot to
    change frequency and gain; scroll on it to change Q.
  - Graphic: ten vertical sliders.
  - Preamp with Auto headroom, Import, Export, Save as, Reset to flat, Bypass.
- **Phones**: full screen. Graphic presets (all built-in starters) open in Graphic; imported
  parametric presets open in the band list. Graphic: the curve on top, then ten sliders with
  0.5 dB steps; double-tap resets a slider to 0. Parametric: the curve and a band list;
  tapping a band opens a sheet with type, frequency, gain and Q steppers. Dots can't be dragged
  on phones.
- Opening a non-graphic preset in Graphic asks "Convert to 10 bands? The curve will be
  approximated." Yes saves a converted copy (each graphic band takes the curve's gain at its
  frequency); the original is never changed.
- Changes are heard as you make them and saved when you leave the editor.
- Every slider and stepper works with the keyboard and screen readers, labelled like
  "125 Hz, +2.0 dB". The curve is decorative; the sliders or band table carry the same values.

## Crossfeed

Off, Light, Medium or Strong, using the Bauer stereophonic-to-binaural (bs2b) filter:

| Setting | Cut-off | Feed |
|---|---|---|
| Light | 700 Hz | 4.5 dB |
| Medium | 700 Hz | 6.0 dB |
| Strong | 650 Hz | 9.5 dB |

Crossfeed only applies to stereo. With mono or multichannel audio it is skipped, and the Signal
Path doesn't list it.

## Per output

Each output remembers its own EQ preset (or none) and crossfeed setting, keyed by the output's
stable id (the same id the Output screen uses). Switching output applies that output's settings.
A new output starts with no EQ and crossfeed Off.

## Crossfade

A playback setting, the same for every output. Off by default; when on, 1–15 s, default 6 s.

- It applies only when a track ends on its own and the next track starts. Manual skips, seeks
  and picking a track cut straight to the new track.
- No fade between consecutive tracks of the same album (same album id), so live albums, mixes
  and CUE rips stay gapless.
- No fade when the two tracks differ in format (sample rate, bit depth, channel count or
  encoding). They change over the usual way, and each track plays in its own format. Mixing
  needs one format, and converting the incoming track would keep it converted after the fade.
- No fade with DSD/DoP, or when either track is shorter than twice the fade.
- The fade is equal-power (cos/sin), starting the set time before the end of the outgoing track.
  The engine already opens the next track early; during the fade it decodes both and mixes them.
  The incoming track's position starts at 0 when its fade-in begins.
- Repeat one never fades.
- During the fade the Signal Path's Processing stage shows **Modified · Crossfade**, and goes
  back to its previous state afterwards.
- `TrackSpec` gains an optional album id for the same-album rule. The app fills it for library
  tracks; streams and files without one count as different albums.

## Screens

### Output screen (desktop and phone)

The selected output gets a **Sound on <output>** card:

- **EQ**: a preset picker (None, built-in, your presets) and **Edit**.
- **Crossfeed**: Off / Light / Medium / Strong.
- The card shows the same Modified wording as the Signal Path when anything is active.
- While casting: "Not applied while casting". With DSD: "Not applied to DSD".

### Settings → Playback

**Crossfade**: a switch and a 1–15 s slider. Help text: "Only between tracks that play on their
own. Never within an album, or between tracks in different formats."

## Storage

The app stores presets, per-output choices and the crossfade setting as JSON in its config
folder (`sound.json`), written atomically. On start, and whenever the output or a setting changes,
it sends the engine the current output's EQ and crossfeed and the crossfade setting. A file that
fails to parse is renamed to `sound.json.bad` and defaults are used; the app says so once.

## Casting

The chain exists only in this device's engine. Casting sends the original stream to the
receiver, so EQ, crossfeed and crossfade don't apply there.

## Testing

Engine (Rust):

- With the chain inactive, output is byte-identical to input (golden test, every PCM format).
- Each filter type matches its analytic magnitude response within 0.1 dB at test frequencies.
- Auto headroom: a +6 dB boost gives −6 dB effective preamp; a full-scale sine through it doesn't
  clip.
- Crossfeed matches reference bs2b values for each setting.
- Dither: error stays within ±1 LSB; float outputs aren't dithered.
- Crossfade: a constant sine across two tracks stays at a constant level (within 0.5 dB); the
  fade starts at the set time before the end; same album, different rate, manual skip and short
  tracks don't fade.
- Changing settings mid-stream applies at the next block without a discontinuity larger than
  the signal's own step.
- Signal Path detail lists the active steps, and "Clipped" when samples clip.

Presets (Rust or TypeScript, wherever parsing lives):

- An Equalizer APO file imports with skipped filters reported; export → import round-trips.

UI (TypeScript):

- Sound card, editor modes, conversion prompt, crossfade setting and casting/DSD notices render
  and are labelled; slider keyboard steps and value labels.

Manual checklist: hear EQ and crossfeed on a USB DAC in exclusive mode and on Android; Signal Path
returns to Bit-perfect with everything off; crossfade on a shuffled playlist, no fade inside an
album; no clicks while dragging an EQ slider.
