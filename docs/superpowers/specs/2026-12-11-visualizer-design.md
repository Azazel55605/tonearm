# Visualizer

Tonearm shows the music it is playing in three visualizer modes and an optional glow behind the
cover. All of them read the samples at the output, after any conversion, so they show what is
heard. Reading the samples never changes them: bit-perfect playback stays bit-perfect.

## Modes and styles

| Mode | Styles |
|---|---|
| **Spectrum** | **Bars**: rounded bars like the Signal Path segments, with a soft glow and slowly falling peak marks. **Curve**: one smooth line with a gradient fill. **Segments**: stacked segments like a hi-fi rack display. |
| **Meters** | **Bars**: horizontal L/R bars on a dB scale, with peak hold, a true-peak readout and a Clip label. **Needles**: two analogue VU meters with VU ballistics. |
| **Scope** | **Waveform**: L and R overlaid, held steady on a rising zero crossing. **Stereo field**: L/R plotted as mid against side; mono is a vertical line, wide stereo a wide cloud. |

- Colours come from the album art (the palette's vibrant colour) and text and line tokens. Status
  colours are never used: the visualizer is not a statement about audio quality.
- Clip is a text label that lights up; it never relies on colour alone.
- The app remembers the last mode, and each mode remembers its own style.

## Where it appears

### Desktop

Now Playing gets a **Visualizer** tab after Signal path. At the top of the tab, a Spectrum /
Meters / Scope switch sits on the left and chips for the current mode's styles sit on the right.
The visualizer fills the rest of the panel.

### Phones

A **Visualizer** button sits next to Lyrics. It swaps the cover for the visualizer the same way
Lyrics does, and the two are mutually exclusive. A single menu in the corner ("Bars ▾") lists all
seven styles grouped by mode. Swiping sideways on the visualizer moves to the previous or next
style, across modes.

### Glow behind the cover

Setting: **Glow behind the cover**: Off / Subtle / Lively, in Advanced materials next to "Tilt the
cover with your phone". Off by default.

- **Lively**: each kick pushes a visible pulse outward. The glow brightens and grows with the bass,
  and the colour fields drift faster when the music is louder.
- **Subtle**: the same beat at about half the size, with a softer rise (about 0.1 s) and a long,
  gentle fall (about 0.5 s) instead of a sharp drop.

It applies wherever the Now Playing glow is shown, on desktop and phones.

### Unavailable

- While casting, the audio plays on another device. The tab or face shows "Not available while
  casting" and the glow stays still.
- When nothing is playing, the visualizer shows its resting state (empty bars, needles at rest,
  flat line).

## Architecture

The engine analyses; the UI only draws.

```
decoder → converter → Sink::write ──► device
                          │ (copy, never blocks)
                          ▼
                    ring buffer ──► analyser thread ──► Tauri Channel ──► canvas
```

### Engine (`crates/tonearm-engine/src/analysis.rs`)

- **Tap.** `Sink::write` copies the block it is about to write into a lock-free ring buffer, as
  `f32` frames with the block's rate and channel count. The copy happens only while someone is
  subscribed; otherwise the tap is a single atomic load. When the ring is full, the oldest audio
  is overwritten; the audio thread never waits.
- **Sync.** The device plays audio later than it is written. The analyser looks back by the
  output's reported buffer depth (`OutputBuffer::queued_ms`), so each frame matches what is coming
  out of the speaker. Without a report it uses the block size.
- **Flush.** Seek, skip, stop and output changes clear the ring along with the output, so stale
  audio doesn't flash on screen. While paused, frames show the decay to rest.
- **Analyser thread.** It wakes at the frame rate (60 fps on desktop, 30 on phones), reads the
  window it needs and computes only what is subscribed:
  - **Spectrum:** a 4096-point FFT with a Hann window (`rustfft`, already a workspace
    dependency), 64 log-spaced bands from 20 Hz to 20 kHz, in dB, smoothed with a fast rise and a
    slower fall. Bands above the rate's Nyquist frequency are empty.
  - **Meters:** per channel, RMS and sample peak over the frame, peak hold (about 1.5 s), true peak
    by 4× oversampling, a clip count (samples at full scale), and a VU value with 300 ms
    ballistics for the needles.
  - **Scope:** 512 points per channel, decimated and held steady on a rising zero crossing.
  - **Stereo field:** up to 1024 L/R pairs.
  - **Glow:** a short-term loudness value and a bass value (energy below about 150 Hz), raw. The
    UI applies the Subtle or Lively shaping.
- **Channels.** Mono is shown as L = R. With more than two channels, the analyser uses the first
  two.
- The thread stops when the last subscriber leaves.

### App (`apps/tonearm-app/src-tauri`)

- `visualizer_subscribe(kinds, channel)` starts or changes a subscription. `kinds` is a set of
  spectrum, meters, scope, stereo and glow, so only the visible style's data is computed. Frames go to the given `tauri::ipc::Channel`, which suits a
  steady stream better than events.
- `visualizer_stop()` ends it.
- The subscription works the same on desktop and Android, since both play through the engine.
- While casting, the command answers with an "unavailable" frame and sends nothing else until
  local playback resumes.

### Frame format

A frame carries the subscribed parts only:

```ts
interface VisualizerFrame {
  available: boolean;
  spectrum?: number[];                    // 64 bands, dB (−90 … 0)
  meters?: { rms: [number, number]; peak: [number, number]; peakHold: [number, number];
             truePeak: number; vu: [number, number]; clips: number };   // dBFS
  scope?: { left: number[]; right: number[] };                          // −1 … 1
  stereo?: number[];                      // interleaved L, R pairs, −1 … 1
  glow?: { loudness: number; bass: number };                            // 0 … 1
}
```

### Design system (`ui/packages/design`)

- **`Visualizer`**: a canvas with the seven renderers. Props: the frame source, mode, style, the
  art palette, and the picker layout (`inline` for desktop, `menu` for phones). The canvas is
  drawn with `requestAnimationFrame` at the device's pixel ratio.
- **Now Playing:** the desktop Visualizer tab, the mobile Visualizer button and face, and the glow
  driven by `glow` values with Subtle or Lively shaping.
- **Settings:** the glow choice in Advanced materials, stored with the other material settings;
  mode and styles are stored alongside.
- **Gallery:** every mode and style with a simulated feed.

## Performance

- Nothing runs while no visualizer or glow is visible: no copy, no thread, no frames.
- The app unsubscribes when the window is hidden or the app goes to the background.
- As JSON, a spectrum frame is about 0.5 KB, a meters frame less, a waveform frame about 8 KB and
  a stereo field frame about 16 KB.
- With reduced motion on, the glow stays still and the visualizer updates 4 times a second.

## Accessibility

- The canvas is hidden from screen readers. The meters have a text readout
  ("L −6.2 dB, R −5.9 dB, true peak −0.4 dB").
- The switch, chips and menu work with the keyboard. Swiping is an extra, not the only way.

## Testing

- **Rust:**
  - a 1 kHz sine peaks in the band that contains 1 kHz;
  - full-scale samples count clips and light Clip;
  - silence reads −∞ (shown as the bottom of the scale);
  - an L-only signal shows on the side axis;
  - inter-sample peaks show in true peak above the sample peak;
  - output samples are identical with and without a subscriber;
  - flushing clears the ring.
- **UI:**
  - mode switching;
  - each mode remembering its style;
  - the unavailable state while casting;
  - the meter text readout;
  - the glow setting.
- **Manual checklist:**
  - smoothness and battery on a real phone;
  - picture and sound in sync through a USB DAC and through PipeWire;
  - the glow on both themes.
