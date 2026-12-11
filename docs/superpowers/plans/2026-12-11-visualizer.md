# Visualizer Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Spectrum, meter and scope visualizers (seven styles) in Now Playing, plus an optional
music-reactive glow behind the cover, fed by the Rust engine's output samples.

**Architecture:** The engine copies each block it writes to the output into a `Tap` (a ring
buffer the audio thread never waits on). A `Visualizer` thread analyses only the subscribed parts
at a fixed frame rate and hands `Frame`s to a callback. The Tauri app streams them to the WebView
over an `ipc::Channel`. In the design system, a `VisualizerHub` merges every on-screen consumer
into one subscription, and canvas renderers draw the frames.

**Tech Stack:** Rust 2024 (`realfft` 3.5.1, already in `Cargo.lock`), Tauri 2 `ipc::Channel`,
React 19, canvas 2D, Vitest + Testing Library.

**Spec:** `docs/superpowers/specs/2026-12-11-visualizer-design.md`

## Global Constraints

- Bit-perfect output stays bit-perfect: the tap only reads samples. A test must prove the output
  is identical with a subscriber.
- The audio thread never blocks on the analyser (`try_lock`, skip on contention).
- Nothing runs while nothing is visible: no copy, no thread, no frames.
- Frame rate: 60 fps on desktop, 30 on phones, 4 with reduced motion.
- Rust: `clippy::pedantic` with `-D warnings`; no `unsafe`. Pin new dependencies in the workspace
  `[workspace.dependencies]` table.
- UI: colours and sizes from tokens and `--ta-art-*` only. No status colours in the visualizer.
  Clip is a text label. Icon-only buttons need a `label`. Copy in sentence case.
- Never edit `ui/packages/design/src/generated/`.
- Glow setting: `Off / Subtle / Lively`, default `Off`, in Advanced materials.
- Commits are small conventional commits ending with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never commit the user's uncommitted
  hunks in `docs/testing/bugs-improvements.md` or `docs/testing/manual-checklist.md`.

## File Structure

**Engine (`crates/tonearm-engine/src/analysis/`)**
- `mod.rs`: `Tap` (ring buffer, subscriber count, delay), `Window`, `Kinds`, `Frame`, `Analyser`
  (builds frames from a window), `Visualizer` (the thread).
- `spectrum.rs`: `Spectrum`, 64 log bands with rise and fall smoothing.
- `meters.rs`: `Meters`: RMS, peak, peak hold, true peak, VU and clips.
- `scope.rs`: `scope()`, `stereo()` and `Glow`.
- Modify `player.rs`: `Engine` owns an `Arc<Tap>`, `Sink::write` feeds it, flushes clear it,
  `Player::tap()`.

**App (`apps/tonearm-app/src-tauri/src/`)**
- `visualizer.rs`: serialisable frame, `visualizer_subscribe` and `visualizer_stop` commands.
- Modify `playback.rs` (expose the tap) and `lib.rs` (state and command registration).

**Design system (`ui/packages/design/src/visualizer/`)**
- `types.ts`: frame, kinds, source, modes, styles table.
- `hub.ts`: `createVisualizerHub`.
- `settings.ts`: the remembered mode and styles store.
- `glow.ts`: `shapeGlow` (pure) and `useReactiveGlow`.
- `draw.ts`: seven pure renderers.
- `simulated.ts`: a fake frame source for the gallery and tests.
- `Visualizer.tsx`: canvas, pickers (`inline` or `menu`), swipe, readout, unavailable state.
- Modify `materials.ts`, `MaterialSettings.tsx`, `NowPlayingView.tsx`, `styles/components.css`,
  `index.ts`, and `gallery/main.tsx`.

**App UI (`apps/tonearm-app/src/`)**
- Modify `bridge.ts` (Tauri transport) and `TonearmApp.tsx` (pass the source, or `null` while
  casting).

---

### Task 1: Engine tap

**Files:**
- Create: `crates/tonearm-engine/src/analysis/mod.rs`
- Modify: `crates/tonearm-engine/src/lib.rs`, `crates/tonearm-engine/src/player.rs`

**Interfaces:**
- Produces:
  - `tonearm_engine::analysis::Tap`:
    - `subscribe(&self)`, `unsubscribe(&self)`, `active(&self) -> bool`;
    - `push(&self, samples: Samples<'_>, format: AudioFormat)`;
    - `clear(&self)`;
    - `set_delay_ms(&self, ms: u64)`;
    - `window(&self, frames: usize) -> Option<Window>`.
  - `Window { rate: u32, left: Vec<f32>, right: Vec<f32> }`.
  - `Player::tap(&self) -> Arc<Tap>`.

- [ ] **Step 1: Write the failing tests** at the end of `analysis/mod.rs`, in a `#[cfg(test)] mod tests`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_core::signal_path::{AudioFormat, SampleEncoding};

    fn fmt(rate: u32, bits: u8, channels: u16) -> AudioFormat {
        AudioFormat { sample_rate: rate, bit_depth: bits, channels, encoding: SampleEncoding::PcmInt }
    }

    #[test]
    fn idle_tap_keeps_nothing() {
        let tap = Tap::default();
        tap.push(Samples::Int(&[1 << 14, -(1 << 14)]), fmt(48_000, 16, 2));
        assert!(tap.window(1).is_none());
    }

    #[test]
    fn normalises_integers_and_splits_channels() {
        let tap = Tap::default();
        tap.subscribe();
        tap.push(Samples::Int(&[16_384, -16_384, 16_384, 0]), fmt(48_000, 16, 2));
        let w = tap.window(2).unwrap();
        assert_eq!(w.rate, 48_000);
        assert!((w.left[0] - 0.5).abs() < 1e-6 && (w.right[0] + 0.5).abs() < 1e-6);
        assert!((w.left[1] - 0.5).abs() < 1e-6 && w.right[1] == 0.0);
    }

    #[test]
    fn mono_is_shown_on_both_sides() {
        let tap = Tap::default();
        tap.subscribe();
        tap.push(Samples::Float(&[0.25, -0.25]), AudioFormat { encoding: SampleEncoding::PcmFloat, ..fmt(44_100, 32, 1) });
        let w = tap.window(2).unwrap();
        assert_eq!(w.left, w.right);
        assert_eq!(w.left, vec![0.25, -0.25]);
    }

    #[test]
    fn the_window_lags_by_the_output_delay() {
        let tap = Tap::default();
        tap.subscribe();
        let ramp: Vec<f32> = (0..1000).map(|i| i as f32 / 1000.0).collect();
        tap.push(Samples::Float(&ramp), AudioFormat { encoding: SampleEncoding::PcmFloat, ..fmt(1000, 32, 1) });
        tap.set_delay_ms(100); // 100 frames at 1 kHz
        let w = tap.window(10).unwrap();
        assert!((w.left[9] - 0.899).abs() < 1e-6, "ends 100 frames before the newest sample");
    }

    #[test]
    fn clear_drops_buffered_audio() {
        let tap = Tap::default();
        tap.subscribe();
        tap.push(Samples::Float(&[0.5; 64]), AudioFormat { encoding: SampleEncoding::PcmFloat, ..fmt(48_000, 32, 1) });
        tap.clear();
        assert!(tap.window(1).unwrap().left.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn dsd_is_not_tapped() {
        let tap = Tap::default();
        tap.subscribe();
        tap.push(Samples::Int(&[0x05_AA_AA; 4]), AudioFormat { encoding: SampleEncoding::Dop, ..fmt(176_400, 24, 2) });
        assert!(tap.window(1).is_none());
    }
}
```

- [ ] **Step 2: Run them and see them fail**

Add `pub mod analysis;` to `crates/tonearm-engine/src/lib.rs` (after `pub mod decode;`).
Run `cargo test -p tonearm-engine analysis`. Expected: compile errors, because `Tap` doesn't exist.

- [ ] **Step 3: Implement `Tap`** at the top of `analysis/mod.rs`:

```rust
//! Read-only analysis of the samples on their way to the output, for the visualizers.
//!
//! The audio thread copies each written block into a [`Tap`] only while someone is
//! subscribed, and never waits for the analyser: if the analyser holds the lock, that
//! block is skipped. Samples sent to the output are never changed.

// Sample maths converts between integer counts and floats on purpose.
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use tonearm_core::signal_path::{AudioFormat, SampleEncoding};

use crate::Samples;

/// After this long without new audio (paused, stopped), the analyser sees silence.
const STALE: Duration = Duration::from_millis(150);
/// The ring holds this much audio plus the delay.
const RING_SECONDS: u32 = 1;
/// Delays longer than this are clamped (no output reports more).
const MAX_DELAY_MS: u64 = 750;

/// Stereo `f32` audio leaving the engine, newest last.
#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub rate: u32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

#[derive(Debug, Default)]
struct Ring {
    left: Vec<f32>,
    right: Vec<f32>,
    /// Frames written since the ring was (re)created.
    written: u64,
    rate: u32,
    last_write: Option<Instant>,
}

impl Ring {
    fn reset(&mut self, rate: u32) {
        let len = (rate * RING_SECONDS) as usize + (u64::from(rate) * MAX_DELAY_MS / 1000) as usize;
        self.left = vec![0.0; len];
        self.right = vec![0.0; len];
        self.written = 0;
        self.rate = rate;
        self.last_write = None;
    }

    fn put(&mut self, l: f32, r: f32) {
        let len = self.left.len();
        let i = (self.written % len as u64) as usize;
        self.left[i] = l;
        self.right[i] = r;
        self.written += 1;
    }
}

/// The samples on their way to the output, for analysis.
#[derive(Debug, Default)]
pub struct Tap {
    subscribers: AtomicUsize,
    delay_ms: AtomicU64,
    ring: Mutex<Ring>,
}

impl Tap {
    pub fn subscribe(&self) {
        self.subscribers.fetch_add(1, Ordering::AcqRel);
    }

    pub fn unsubscribe(&self) {
        let _ = self
            .subscribers
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1));
    }

    #[must_use]
    pub fn active(&self) -> bool {
        self.subscribers.load(Ordering::Acquire) > 0
    }

    /// How far the device plays behind what was written.
    pub fn set_delay_ms(&self, ms: u64) {
        self.delay_ms.store(ms.min(MAX_DELAY_MS), Ordering::Release);
    }

    /// Copies a block that is being written to the output. Called on the audio thread.
    pub fn push(&self, samples: Samples<'_>, format: AudioFormat) {
        if !self.active()
            || !matches!(format.encoding, SampleEncoding::PcmInt | SampleEncoding::PcmFloat)
        {
            return;
        }
        let mut ring = match self.ring.try_lock() {
            Ok(ring) => ring,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        if ring.rate != format.sample_rate || ring.left.is_empty() {
            ring.reset(format.sample_rate);
        }
        let channels = usize::from(format.channels.max(1));
        let scale = 1.0 / (1_u64 << (format.bit_depth.clamp(1, 32) - 1)) as f32;
        match samples {
            Samples::Int(s) => {
                for f in s.chunks_exact(channels) {
                    let l = f[0] as f32 * scale;
                    ring.put(l, f.get(1).map_or(l, |r| *r as f32 * scale));
                }
            }
            Samples::Float(s) => {
                for f in s.chunks_exact(channels) {
                    ring.put(f[0], *f.get(1).unwrap_or(&f[0]));
                }
            }
        }
        ring.last_write = Some(Instant::now());
    }

    /// Drops buffered audio (seek, skip, stop, output change).
    pub fn clear(&self) {
        let mut ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
        ring.left.fill(0.0);
        ring.right.fill(0.0);
        ring.last_write = None;
    }

    /// The last `frames` frames the listener hears now, or `None` before any audio.
    #[must_use]
    pub fn window(&self, frames: usize) -> Option<Window> {
        let ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
        if ring.left.is_empty() {
            return None;
        }
        let len = ring.left.len();
        let frames = frames.min(len - (u64::from(ring.rate) * MAX_DELAY_MS / 1000) as usize);
        let silent = ring.last_write.is_none_or(|t| t.elapsed() > STALE);
        if silent {
            return Some(Window { rate: ring.rate, left: vec![0.0; frames], right: vec![0.0; frames] });
        }
        let delay = u64::from(ring.rate) * self.delay_ms.load(Ordering::Acquire) / 1000;
        let end = ring.written.saturating_sub(delay);
        let mut w = Window { rate: ring.rate, left: Vec::with_capacity(frames), right: Vec::with_capacity(frames) };
        for k in (0..frames as u64).rev() {
            match end.checked_sub(k + 1) {
                Some(n) => {
                    let i = (n % len as u64) as usize;
                    w.left.push(ring.left[i]);
                    w.right.push(ring.right[i]);
                }
                None => {
                    w.left.push(0.0);
                    w.right.push(0.0);
                }
            }
        }
        Some(w)
    }
}
```

- [ ] **Step 4: Wire the tap into the engine** (`player.rs`):
  - Add `tap: Arc<crate::analysis::Tap>` to `Engine` and `tap: Arc::new(crate::analysis::Tap::default())` in `Engine::new`. Import `std::sync::Arc` if missing.
  - Change `Sink::write` and `Sink::drain` to take `tap: &crate::analysis::Tap`. After each successful `self.session.write(x)`, call `tap.push(x, self.session.accepted_format())`:

```rust
    fn write(&mut self, block: &Block, tap: &crate::analysis::Tap) -> tonearm_core::Result<()> {
        let samples = match self.converter.as_mut() {
            Some(c) => {
                let out = c.process(block);
                if out.is_empty() {
                    return Ok(());
                }
                self.session.write(out.samples())?;
                tap.push(out.samples(), self.session.accepted_format());
                return Ok(());
            }
            None => block.samples(),
        };
        self.session.write(samples)?;
        tap.push(samples, self.session.accepted_format());
        Ok(())
    }
```

  - In `Sink::drain`, push the converter's `tail` after writing it.
  - In `pump`, `Some(k) => k.write(&block),` becomes `Some(k) => k.write(&block, &self.tap),`. Borrow the tap first if the borrow checker objects: `let tap = Arc::clone(&self.tap);`.
  - Every other `.drain()` call passes `&self.tap` (or the cloned `Arc`).
  - `Engine::flush` also calls `self.tap.clear();`. So does `change_output`, after the drain.
  - Where `pump` emits `Event::OutputBuffer(levels)`, also call `self.tap.set_delay_ms(levels.queued_ms.unwrap_or(0));`.
  - `Player::spawn`: build the engine before the thread, keep its tap, and store it on `Player`:

```rust
    pub fn spawn(output: Box<dyn AudioOutput>) -> (Self, Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        let (events, event_rx) = mpsc::channel();
        let engine = Engine::new(output, events);
        let tap = Arc::clone(&engine.tap);
        let thread = std::thread::Builder::new()
            .name("tonearm-player".into())
            .spawn(move || engine.run(&rx))
            .expect("start the player thread");
        (Self { tx: Some(tx), thread: Some(thread), tap }, event_rx)
    }

    /// The output samples, for visualizers.
    #[must_use]
    pub fn tap(&self) -> Arc<crate::analysis::Tap> {
        Arc::clone(&self.tap)
    }
```

  Add `tap: Arc<crate::analysis::Tap>` to `struct Player`. `#[derive(Debug)]` still works, because `Tap` derives `Debug`.

- [ ] **Step 5: Add the bit-perfect test** to `mod output_tests` in `player.rs`:

```rust
    #[test]
    fn a_subscribed_tap_leaves_the_output_identical() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tap.wav");
        let samples = signal(48_000, 2, 24, 9);
        write_wav(&path, 48_000, 24, 2, &samples);
        let out = MemoryOutput::new();
        let (tx, _) = mpsc::channel();
        let mut engine = Engine::new(Box::new(out.clone()), tx);
        engine.tap.subscribe();
        engine.handle(Command::Load { queue: vec![TrackSpec::file("t", &path)], start: 0, play: true });
        while engine.state == PlaybackState::Playing {
            engine.pump();
        }
        assert_eq!(out.log().int, samples);
        assert!(engine.tap.window(16).is_some());
    }
```

- [ ] **Step 6: Run the tests**

Run `cargo test -p tonearm-engine` and `cargo clippy -p tonearm-engine --all-targets -- -D warnings`.
Expected: all pass, with no warnings.

- [ ] **Step 7: Commit**

```bash
git add crates/tonearm-engine/src/analysis crates/tonearm-engine/src/lib.rs crates/tonearm-engine/src/player.rs
git commit -m "feat(engine): tap the output samples for visualizers

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: Spectrum

**Files:**
- Create: `crates/tonearm-engine/src/analysis/spectrum.rs`
- Modify: `Cargo.toml` (workspace), `crates/tonearm-engine/Cargo.toml`, `analysis/mod.rs` (`mod spectrum; pub use spectrum::{Spectrum, BANDS, SPECTRUM_FLOOR_DB};`)

**Interfaces:**
- Consumes: `Window` (Task 1).
- Produces:
  - `pub const BANDS: usize = 64;`
  - `pub const SPECTRUM_FLOOR_DB: f32 = -90.0;`
  - `Spectrum::default()`
  - `Spectrum::frames_needed(rate: u32) -> usize`
  - `Spectrum::bands(&mut self, w: &Window, dt: f32) -> [f32; BANDS]`, with values in dB from −90 to 0
  - `pub fn band_edges() -> [f32; BANDS + 1]`

- [ ] **Step 1: Add the dependency**

Root `Cargo.toml`, under `[workspace.dependencies]`, next to `rubato`:

```toml
realfft = "3.5.1"
```

`crates/tonearm-engine/Cargo.toml`, under `[dependencies]`:

```toml
realfft.workspace = true
```

`realfft` 3.5.1 is already in `Cargo.lock` through `rubato`, so nothing new is downloaded.

- [ ] **Step 2: Write the failing tests** (at the bottom of `spectrum.rs`):

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, rate: u32, frames: usize, amp: f32) -> Window {
        let s: Vec<f32> = (0..frames)
            .map(|i| amp * (std::f32::consts::TAU * freq * i as f32 / rate as f32).sin())
            .collect();
        Window { rate, left: s.clone(), right: s }
    }

    fn band_of(freq: f32) -> usize {
        band_edges().windows(2).position(|e| freq >= e[0] && freq < e[1]).unwrap()
    }

    #[test]
    fn a_sine_peaks_in_its_own_band() {
        for rate in [44_100, 96_000, 384_000] {
            let mut s = Spectrum::default();
            let w = sine(1000.0, rate, Spectrum::frames_needed(rate), 1.0);
            let b = s.bands(&w, 1.0);
            let peak = (0..BANDS).max_by(|a, c| b[*a].total_cmp(&b[*c])).unwrap();
            assert_eq!(peak, band_of(1000.0), "rate {rate}");
            assert!(b[peak] > -3.0, "a full-scale sine reads near 0 dB, got {}", b[peak]);
        }
    }

    #[test]
    fn silence_reads_the_floor() {
        let mut s = Spectrum::default();
        let b = s.bands(&sine(1000.0, 48_000, 4096, 0.0), 1.0);
        assert!(b.iter().all(|v| (*v - SPECTRUM_FLOOR_DB).abs() < 1e-3));
    }

    #[test]
    fn bands_above_nyquist_stay_empty() {
        let mut s = Spectrum::default();
        let b = s.bands(&sine(5000.0, 22_050, Spectrum::frames_needed(22_050), 1.0), 1.0);
        assert!((b[BANDS - 1] - SPECTRUM_FLOOR_DB).abs() < 1e-3);
        assert!(b[band_of(5000.0)] > -6.0);
    }

    #[test]
    fn bars_rise_at_once_and_fall_slowly() {
        let mut s = Spectrum::default();
        let rate = 48_000;
        let n = Spectrum::frames_needed(rate);
        let loud = s.bands(&sine(1000.0, rate, n, 1.0), 1.0 / 60.0)[band_of(1000.0)];
        let next = s.bands(&sine(1000.0, rate, n, 0.0), 1.0 / 60.0)[band_of(1000.0)];
        assert!(next < loud && next > loud - 2.0, "falls about 1 dB per frame at 60 fps");
    }
}
```

- [ ] **Step 3: Run them and see them fail**

Run `cargo test -p tonearm-engine spectrum`. Expected: compile errors.

- [ ] **Step 4: Implement** (top of `spectrum.rs`):

```rust
//! 64 log-spaced bands from 20 Hz to 20 kHz.

use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex};

use super::Window;

pub const BANDS: usize = 64;
pub const SPECTRUM_FLOOR_DB: f32 = -90.0;
/// How fast a bar falls, in dB per second. Rises are immediate.
const FALL_DB_PER_SEC: f32 = 60.0;
const LOW_HZ: f32 = 20.0;
const HIGH_HZ: f32 = 20_000.0;

/// Band edges in Hz, `BANDS + 1` values from 20 Hz to 20 kHz.
#[must_use]
pub fn band_edges() -> [f32; BANDS + 1] {
    std::array::from_fn(|i| LOW_HZ * (HIGH_HZ / LOW_HZ).powf(i as f32 / BANDS as f32))
}

pub struct Spectrum {
    planner: RealFftPlanner<f32>,
    fft: Option<(usize, Arc<dyn RealToComplex<f32>>, Vec<f32>)>,
    smoothed: [f32; BANDS],
}

impl Default for Spectrum {
    fn default() -> Self {
        Self { planner: RealFftPlanner::new(), fft: None, smoothed: [SPECTRUM_FLOOR_DB; BANDS] }
    }
}

impl std::fmt::Debug for Spectrum {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spectrum").field("smoothed", &self.smoothed).finish_non_exhaustive()
    }
}

impl Spectrum {
    /// FFT length for a rate: about 12 Hz per bin at any rate (4096 at 44.1/48 kHz).
    #[must_use]
    pub fn frames_needed(rate: u32) -> usize {
        ((rate / 12) as usize).next_power_of_two().max(2048)
    }

    /// Band levels in dB, smoothed over time. `dt` is the time since the last call, in seconds.
    pub fn bands(&mut self, w: &Window, dt: f32) -> [f32; BANDS] {
        let n = Self::frames_needed(w.rate);
        if self.fft.as_ref().is_none_or(|(len, ..)| *len != n) {
            let fft = self.planner.plan_fft_forward(n);
            let hann = (0..n)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
                .collect();
            self.fft = Some((n, fft, hann));
        }
        let (_, fft, hann) = self.fft.as_ref().expect("planned above");
        let offset = w.left.len().saturating_sub(n);
        let mut input: Vec<f32> = (0..n)
            .map(|i| {
                let j = offset + i;
                let s = match (w.left.get(j), w.right.get(j)) {
                    (Some(l), Some(r)) => 0.5 * (l + r),
                    _ => 0.0,
                };
                s * hann[i]
            })
            .collect();
        let mut out = fft.make_output_vec();
        if fft.process(&mut input, &mut out).is_err() {
            return self.smoothed;
        }
        // A full-scale sine has magnitude n/4 after a Hann window.
        let norm = 4.0 / n as f32;
        let hz_per_bin = w.rate as f32 / n as f32;
        let nyquist = w.rate as f32 / 2.0;
        let edges = band_edges();
        let fall = FALL_DB_PER_SEC * dt;
        for b in 0..BANDS {
            let (lo, hi) = (edges[b], edges[b + 1]);
            let db = if lo >= nyquist {
                SPECTRUM_FLOOR_DB
            } else {
                let first = (lo / hz_per_bin).floor() as usize;
                let last = ((hi / hz_per_bin).ceil() as usize).max(first + 1).min(out.len());
                let mag = out[first.min(out.len() - 1)..last]
                    .iter()
                    .map(|c| c.norm() * norm)
                    .fold(0.0_f32, f32::max);
                (20.0 * mag.max(1e-9).log10()).clamp(SPECTRUM_FLOOR_DB, 0.0)
            };
            let prev = self.smoothed[b];
            self.smoothed[b] = if db >= prev { db } else { (prev - fall).max(db) };
        }
        self.smoothed
    }
}
```

The `bands_above_nyquist_stay_empty` test uses 22 050 Hz, so its Nyquist frequency is 11 025 Hz
and the top bands (11 025 Hz to 20 kHz) must read the floor. The low bands are narrower than one
bin, so neighbouring narrow bands can share a bin; the bin range is widened to at least one bin.

- [ ] **Step 5: Run the tests**

Run `cargo test -p tonearm-engine spectrum` and `cargo clippy -p tonearm-engine --all-targets -- -D warnings`.
Expected: pass.

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml Cargo.lock crates/tonearm-engine
git commit -m "feat(engine): log-band spectrum for the visualizer

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: Meters, scope, stereo field and glow values

**Files:**
- Create: `crates/tonearm-engine/src/analysis/meters.rs`, `crates/tonearm-engine/src/analysis/scope.rs`
- Modify: `analysis/mod.rs` (`mod meters; mod scope; pub use meters::{Meters, MeterReading, METER_FLOOR_DB}; pub use scope::{scope, stereo, Glow, GlowReading, SCOPE_POINTS, STEREO_PAIRS};`)

**Interfaces:**
- Consumes: `Window`.
- Produces:
  - `Meters::default()`
  - `Meters::read(&mut self, w: &Window, frame_frames: usize, dt: f32) -> MeterReading`
  - `MeterReading { rms: [f32; 2], peak: [f32; 2], peak_hold: [f32; 2], true_peak: f32, vu: [f32; 2], clips: u32 }`, in dBFS with a floor of −120
  - `scope(w: &Window) -> ([f32; SCOPE_POINTS], [f32; SCOPE_POINTS])` with `SCOPE_POINTS = 512`
  - `stereo(w: &Window) -> Vec<f32>`: interleaved L, R pairs, at most `STEREO_PAIRS = 1024`
  - `Glow::default()`
  - `Glow::read(&mut self, w: &Window, frame_frames: usize) -> GlowReading { loudness: f32, bass: f32 }`, each from 0 to 1

- [ ] **Step 1: Write the failing tests**

`meters.rs` tests:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn w(left: Vec<f32>, right: Vec<f32>) -> Window { Window { rate: 48_000, left, right } }

    #[test]
    fn silence_reads_the_floor() {
        let mut m = Meters::default();
        let r = m.read(&w(vec![0.0; 800], vec![0.0; 800]), 800, 1.0 / 60.0);
        assert_eq!(r.peak, [METER_FLOOR_DB; 2]);
        assert_eq!(r.rms, [METER_FLOOR_DB; 2]);
        assert_eq!(r.clips, 0);
    }

    #[test]
    fn full_scale_counts_clips() {
        let mut m = Meters::default();
        let mut l = vec![0.5; 800];
        l[10] = 1.0;
        l[11] = -1.0;
        let r = m.read(&w(l, vec![0.0; 800]), 800, 1.0 / 60.0);
        assert_eq!(r.clips, 2);
        assert!(r.peak[0].abs() < 1e-4);
    }

    #[test]
    fn a_sine_reads_minus_three_db_rms() {
        let s: Vec<f32> = (0..4800).map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / 48_000.0).sin()).collect();
        let mut m = Meters::default();
        let r = m.read(&w(s.clone(), s), 4800, 0.1);
        assert!((r.rms[0] + 3.01).abs() < 0.05, "{}", r.rms[0]);
    }

    #[test]
    fn true_peak_finds_peaks_between_samples() {
        // fs/4 at 45°: every sample is ±0.707, the wave itself reaches 1.0.
        let s: Vec<f32> = (0..800)
            .map(|i| (std::f32::consts::FRAC_PI_2 * i as f32 + std::f32::consts::FRAC_PI_4).sin())
            .collect();
        let mut m = Meters::default();
        let r = m.read(&w(s.clone(), s), 800, 1.0 / 60.0);
        assert!((r.peak[0] + 3.01).abs() < 0.05);
        assert!(r.true_peak > -0.5, "true peak {}", r.true_peak);
    }

    #[test]
    fn peak_hold_stays_then_falls() {
        let mut m = Meters::default();
        m.read(&w(vec![1.0; 800], vec![1.0; 800]), 800, 0.1);
        let held = m.read(&w(vec![0.0; 800], vec![0.0; 800]), 800, 1.0);
        assert!(held.peak_hold[0] > -0.01);
        let fallen = m.read(&w(vec![0.0; 800], vec![0.0; 800]), 800, 1.0);
        assert!(fallen.peak_hold[0] < -10.0);
    }
}
```

`scope.rs` tests:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, freq: f32, frames: usize, phase: f32) -> Vec<f32> {
        (0..frames).map(|i| (std::f32::consts::TAU * freq * i as f32 / rate as f32 + phase).sin()).collect()
    }

    #[test]
    fn the_waveform_starts_on_a_rising_zero_crossing() {
        for phase in [0.3, 1.9, 4.0] {
            let s = sine(48_000, 200.0, 4800, phase);
            let (l, _) = scope(&Window { rate: 48_000, left: s.clone(), right: s });
            assert!(l[0].abs() < 0.05 && l[3] > l[0], "phase {phase}: starts {} then {}", l[0], l[3]);
        }
    }

    #[test]
    fn left_only_sits_on_the_side_axis() {
        let s = sine(48_000, 440.0, 2048, 0.0);
        let pairs = stereo(&Window { rate: 48_000, left: s, right: vec![0.0; 2048] });
        assert_eq!(pairs.len(), STEREO_PAIRS * 2);
        assert!(pairs.chunks(2).all(|p| p[1] == 0.0));
        assert!(pairs.chunks(2).any(|p| p[0].abs() > 0.5));
    }

    #[test]
    fn glow_follows_bass_not_treble() {
        let mut g = Glow::default();
        let bass = g.read(&Window { rate: 48_000, left: sine(48_000, 60.0, 4800, 0.0), right: sine(48_000, 60.0, 4800, 0.0) }, 4800);
        let mut g = Glow::default();
        let treble = g.read(&Window { rate: 48_000, left: sine(48_000, 5000.0, 4800, 0.0), right: sine(48_000, 5000.0, 4800, 0.0) }, 4800);
        assert!(bass.bass > 0.6 && treble.bass < 0.3, "bass {} treble {}", bass.bass, treble.bass);
        assert!(bass.loudness > 0.6 && treble.loudness > 0.6);
    }

    #[test]
    fn silence_has_no_glow() {
        let mut g = Glow::default();
        let r = g.read(&Window { rate: 48_000, left: vec![0.0; 800], right: vec![0.0; 800] }, 800);
        assert_eq!((r.loudness, r.bass), (0.0, 0.0));
    }
}
```

- [ ] **Step 2: Run them and see them fail**

Run `cargo test -p tonearm-engine analysis`. Expected: compile errors.

- [ ] **Step 3: Implement `meters.rs`**

```rust
//! Level meters: RMS, sample peak, peak hold, true peak, VU and clips.

use super::Window;

pub const METER_FLOOR_DB: f32 = -120.0;
/// Peak hold stays this long, then falls.
const HOLD_SECS: f32 = 1.5;
const HOLD_FALL_DB_PER_SEC: f32 = 20.0;
/// VU meters reach 99% of a step in 300 ms: a one-pole with τ = 300 ms / ln 100.
const VU_TAU: f32 = 0.300 / 4.605;
/// Anything at or above this counts as full scale (16-bit max is 32767/32768).
const CLIP: f32 = 0.999_9;
/// 4× oversampling, 8 taps per phase (Hann-windowed sinc).
const OVERSAMPLE: usize = 4;
const TAPS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterReading {
    pub rms: [f32; 2],
    pub peak: [f32; 2],
    pub peak_hold: [f32; 2],
    pub true_peak: f32,
    pub vu: [f32; 2],
    pub clips: u32,
}

#[derive(Debug, Clone)]
pub struct Meters {
    hold: [f32; 2],
    held_for: [f32; 2],
    vu: [f32; 2],
    phases: [[f32; TAPS]; OVERSAMPLE],
}

fn db(linear: f32) -> f32 {
    if linear <= 0.0 { METER_FLOOR_DB } else { (20.0 * linear.log10()).max(METER_FLOOR_DB) }
}

impl Default for Meters {
    fn default() -> Self {
        let phases = std::array::from_fn(|p| {
            std::array::from_fn(|t| {
                let x = t as f32 - (TAPS / 2) as f32 + 1.0 - p as f32 / OVERSAMPLE as f32;
                let sinc = if x == 0.0 { 1.0 } else { (std::f32::consts::PI * x).sin() / (std::f32::consts::PI * x) };
                let window = 0.5 + 0.5 * (std::f32::consts::PI * x / (TAPS / 2) as f32).cos();
                sinc * window
            })
        });
        Self { hold: [METER_FLOOR_DB; 2], held_for: [0.0; 2], vu: [0.0; 2], phases }
    }
}

impl Meters {
    /// Reads the last `frame_frames` frames of `w`. `dt` is the time since the last read.
    pub fn read(&mut self, w: &Window, frame_frames: usize, dt: f32) -> MeterReading {
        let n = frame_frames.min(w.left.len());
        let start = w.left.len() - n;
        let mut out = MeterReading {
            rms: [METER_FLOOR_DB; 2],
            peak: [METER_FLOOR_DB; 2],
            peak_hold: [METER_FLOOR_DB; 2],
            true_peak: METER_FLOOR_DB,
            vu: [METER_FLOOR_DB; 2],
            clips: 0,
        };
        let mut true_peak = 0.0_f32;
        for (c, ch) in [&w.left, &w.right].into_iter().enumerate() {
            let s = &ch[start..];
            let (mut sum, mut peak) = (0.0_f32, 0.0_f32);
            for x in s {
                sum += x * x;
                peak = peak.max(x.abs());
                if x.abs() >= CLIP {
                    out.clips += 1;
                }
            }
            let rms = if n == 0 { 0.0 } else { (sum / n as f32).sqrt() };
            out.rms[c] = db(rms);
            out.peak[c] = db(peak);
            // Oversample for the true peak, using the taps before the frame as history.
            for i in start..ch.len() {
                for phase in &self.phases {
                    let mut acc = 0.0;
                    for (t, k) in phase.iter().enumerate() {
                        let j = (i + t + 1).checked_sub(TAPS / 2 + 1).and_then(|j| ch.get(j));
                        acc += k * j.copied().unwrap_or(0.0);
                    }
                    true_peak = true_peak.max(acc.abs());
                }
            }
            true_peak = true_peak.max(peak);
            // Peak hold.
            if out.peak[c] >= self.hold[c] {
                self.hold[c] = out.peak[c];
                self.held_for[c] = 0.0;
            } else {
                self.held_for[c] += dt;
                if self.held_for[c] > HOLD_SECS {
                    self.hold[c] = (self.hold[c] - HOLD_FALL_DB_PER_SEC * dt).max(out.peak[c]);
                }
            }
            out.peak_hold[c] = self.hold[c];
            // VU ballistics on the RMS level.
            let k = 1.0 - (-dt / VU_TAU).exp();
            self.vu[c] += (rms - self.vu[c]) * k;
            out.vu[c] = db(self.vu[c]);
        }
        out.true_peak = db(true_peak);
        out
    }
}
```

In `peak_hold_stays_then_falls`, the first read of silence is 1.0 s after the peak, which is
under the 1.5 s hold, so the hold stays. The second read is 2.0 s after the peak, so it falls by
20 dB per second of `dt`. Each loop's `dt` is the whole frame time.

- [ ] **Step 4: Implement `scope.rs`**

```rust
//! The waveform, the stereo field, and the glow's loudness and bass values.

use super::Window;

pub const SCOPE_POINTS: usize = 512;
pub const STEREO_PAIRS: usize = 1024;
/// The waveform shows 20 ms.
const SCOPE_SECS: f32 = 0.020;
/// Bass is energy below this.
const BASS_HZ: f32 = 150.0;
/// Loudness and bass map −60…0 dBFS RMS to 0…1.
const RANGE_DB: f32 = 60.0;

/// L and R over 20 ms, starting at the last rising zero crossing that leaves room for 20 ms.
#[must_use]
pub fn scope(w: &Window) -> ([f32; SCOPE_POINTS], [f32; SCOPE_POINTS]) {
    let span = ((w.rate as f32 * SCOPE_SECS) as usize).max(SCOPE_POINTS).min(w.left.len());
    let latest = w.left.len() - span;
    let mono = |i: usize| w.left[i] + w.right[i];
    let start = (1..=latest).rev().find(|&i| mono(i - 1) < 0.0 && mono(i) >= 0.0).unwrap_or(latest);
    let pick = |ch: &[f32]| std::array::from_fn(|k| ch[start + k * span / SCOPE_POINTS]);
    (pick(&w.left), pick(&w.right))
}

/// Up to [`STEREO_PAIRS`] L, R pairs from the newest audio, interleaved.
#[must_use]
pub fn stereo(w: &Window) -> Vec<f32> {
    let n = w.left.len().min(STEREO_PAIRS);
    let start = w.left.len() - n;
    (start..w.left.len()).flat_map(|i| [w.left[i], w.right[i]]).collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlowReading {
    pub loudness: f32,
    pub bass: f32,
}

/// Two one-pole low-passes kept across frames, so bass is continuous.
#[derive(Debug, Clone, Default)]
pub struct Glow {
    low: [f32; 2],
}

fn level(sum_sq: f32, n: usize) -> f32 {
    if n == 0 || sum_sq <= 0.0 {
        return 0.0;
    }
    let db = 10.0 * (sum_sq / n as f32).log10();
    ((db + RANGE_DB) / RANGE_DB).clamp(0.0, 1.0)
}

impl Glow {
    pub fn read(&mut self, w: &Window, frame_frames: usize) -> GlowReading {
        let n = frame_frames.min(w.left.len());
        let start = w.left.len() - n;
        let a = 1.0 - (-std::f32::consts::TAU * BASS_HZ / w.rate as f32).exp();
        let (mut all, mut low) = (0.0_f32, 0.0_f32);
        for i in start..w.left.len() {
            let m = 0.5 * (w.left[i] + w.right[i]);
            all += m * m;
            self.low[0] += (m - self.low[0]) * a;
            self.low[1] += (self.low[0] - self.low[1]) * a;
            low += self.low[1] * self.low[1];
        }
        GlowReading { loudness: level(all, n), bass: level(low, n) }
    }
}
```

Two poles are needed: with one, a full-scale 5 kHz tone still reads about 0.44 as bass.
With two, 60 Hz reads about 0.93 and 5 kHz reads 0.

`scope()` searches back from the newest point that still has a full 20 ms after it, so the
waveform always starts on a rising crossing. It falls back to that latest start in silence.

- [ ] **Step 5: Run the tests**

Run `cargo test -p tonearm-engine analysis` and `cargo clippy -p tonearm-engine --all-targets -- -D warnings`.
Expected: pass.

- [ ] **Step 6: Commit**

```bash
git add crates/tonearm-engine/src/analysis
git commit -m "feat(engine): meters, scope, stereo field and glow values

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 4: Analyser and visualizer thread

**Files:**
- Modify: `crates/tonearm-engine/src/analysis/mod.rs`

**Interfaces:**
- Consumes: `Tap`, `Spectrum`, `Meters`, `scope`, `stereo` and `Glow` (Tasks 1–3).
- Produces:
  - `Kinds { spectrum, meters, scope, stereo, glow: bool }`, which derives `Default`, `Clone`, `Copy`, `Debug` and `PartialEq`
  - `Frame { spectrum: Option<[f32; BANDS]>, meters: Option<MeterReading>, scope: Option<([f32; SCOPE_POINTS], [f32; SCOPE_POINTS])>, stereo: Option<Vec<f32>>, glow: Option<GlowReading> }`
  - `Analyser::new(kinds: Kinds, fps: u32)`
  - `Analyser::frame(&mut self, w: &Window) -> Frame`
  - `Analyser::frames_needed(&self, rate: u32) -> usize`
  - `Visualizer::start(tap: Arc<Tap>, kinds: Kinds, fps: u32, send: impl FnMut(Frame) -> bool + Send + 'static) -> Visualizer`. Dropping it stops and joins the thread and unsubscribes.

- [ ] **Step 1: Write the failing tests** (in `analysis/mod.rs` `mod tests`):

```rust
    #[test]
    fn frames_carry_only_what_is_subscribed() {
        let mut a = Analyser::new(Kinds { meters: true, glow: true, ..Kinds::default() }, 60);
        let f = a.frame(&Window { rate: 48_000, left: vec![0.1; 4096], right: vec![0.1; 4096] });
        assert!(f.meters.is_some() && f.glow.is_some());
        assert!(f.spectrum.is_none() && f.scope.is_none() && f.stereo.is_none());
    }

    #[test]
    fn the_thread_sends_frames_and_stops_when_dropped() {
        use std::sync::mpsc;
        let tap = std::sync::Arc::new(Tap::default());
        let (tx, rx) = mpsc::channel();
        let v = Visualizer::start(std::sync::Arc::clone(&tap), Kinds { spectrum: true, ..Kinds::default() }, 60, move |f| tx.send(f).is_ok());
        assert!(tap.active());
        tap.push(Samples::Float(&[0.5; 9600]), AudioFormat { encoding: SampleEncoding::PcmFloat, ..fmt(48_000, 32, 2) });
        let f = rx.recv_timeout(std::time::Duration::from_secs(1)).unwrap();
        assert!(f.spectrum.is_some());
        drop(v);
        assert!(!tap.active());
    }

    #[test]
    fn a_closed_receiver_ends_the_thread() {
        let tap = std::sync::Arc::new(Tap::default());
        let v = Visualizer::start(std::sync::Arc::clone(&tap), Kinds { glow: true, ..Kinds::default() }, 60, |_| false);
        tap.push(Samples::Float(&[0.5; 960]), AudioFormat { encoding: SampleEncoding::PcmFloat, ..fmt(48_000, 32, 2) });
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(v.finished());
    }
```

- [ ] **Step 2: Run them and see them fail**

Run `cargo test -p tonearm-engine analysis`. Expected: compile errors.

- [ ] **Step 3: Implement** in `analysis/mod.rs` (below `Tap`):

```rust
/// What a subscriber wants in each frame.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Kinds {
    pub spectrum: bool,
    pub meters: bool,
    pub scope: bool,
    pub stereo: bool,
    pub glow: bool,
}

/// One visualizer frame. Parts that weren't subscribed are `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    pub spectrum: Option<[f32; BANDS]>,
    pub meters: Option<MeterReading>,
    pub scope: Option<([f32; SCOPE_POINTS], [f32; SCOPE_POINTS])>,
    pub stereo: Option<Vec<f32>>,
    pub glow: Option<GlowReading>,
}

/// Turns windows of output audio into frames.
#[derive(Debug)]
pub struct Analyser {
    kinds: Kinds,
    fps: u32,
    spectrum: Spectrum,
    meters: Meters,
    glow: Glow,
}

impl Analyser {
    #[must_use]
    pub fn new(kinds: Kinds, fps: u32) -> Self {
        Self { kinds, fps: fps.clamp(1, 120), spectrum: Spectrum::default(), meters: Meters::default(), glow: Glow::default() }
    }

    /// Frames of audio in one visualizer frame.
    fn frame_frames(&self, rate: u32) -> usize {
        (rate / self.fps).max(1) as usize
    }

    /// How much audio a frame reads.
    #[must_use]
    pub fn frames_needed(&self, rate: u32) -> usize {
        let mut n = self.frame_frames(rate) + 16;
        if self.kinds.spectrum {
            n = n.max(Spectrum::frames_needed(rate));
        }
        if self.kinds.scope {
            n = n.max((rate / 25) as usize);
        }
        if self.kinds.stereo {
            n = n.max(STEREO_PAIRS);
        }
        n
    }

    pub fn frame(&mut self, w: &Window) -> Frame {
        let dt = 1.0 / self.fps as f32;
        let ff = self.frame_frames(w.rate);
        Frame {
            spectrum: self.kinds.spectrum.then(|| self.spectrum.bands(w, dt)),
            meters: self.kinds.meters.then(|| self.meters.read(w, ff, dt)),
            scope: self.kinds.scope.then(|| scope(w)),
            stereo: self.kinds.stereo.then(|| stereo(w)),
            glow: self.kinds.glow.then(|| self.glow.read(w, ff)),
        }
    }
}

/// A running analyser thread. Dropping it stops the thread.
#[derive(Debug)]
pub struct Visualizer {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    tap: std::sync::Arc<Tap>,
}

impl Visualizer {
    /// Starts analysing at `fps` and sends each frame to `send` until it returns `false`.
    ///
    /// # Panics
    /// Panics if the OS can't start a thread.
    pub fn start(
        tap: std::sync::Arc<Tap>,
        kinds: Kinds,
        fps: u32,
        mut send: impl FnMut(Frame) -> bool + Send + 'static,
    ) -> Self {
        use std::sync::atomic::AtomicBool;
        tap.subscribe();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let (flag, source) = (std::sync::Arc::clone(&stop), std::sync::Arc::clone(&tap));
        let thread = std::thread::Builder::new()
            .name("tonearm-visualizer".into())
            .spawn(move || {
                let mut analyser = Analyser::new(kinds, fps);
                let period = Duration::from_secs(1) / analyser.fps;
                let mut next = Instant::now();
                while !flag.load(Ordering::Acquire) {
                    if let Some(w) = source.window(analyser.frames_needed(source.rate().max(1))) {
                        if !send(analyser.frame(&w)) {
                            break;
                        }
                    }
                    next += period;
                    let now = Instant::now();
                    if next > now {
                        std::thread::sleep(next - now);
                    } else {
                        next = now;
                    }
                }
                flag.store(true, Ordering::Release);
            })
            .expect("start the visualizer thread");
        Self { stop, thread: Some(thread), tap }
    }

    /// True once the thread has ended (the receiver went away).
    #[must_use]
    pub fn finished(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

impl Drop for Visualizer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.tap.unsubscribe();
    }
}
```

Add `Tap::rate(&self) -> u32`:

```rust
    /// The rate of the audio in the ring (0 before any audio).
    #[must_use]
    pub fn rate(&self) -> u32 {
        self.ring.lock().unwrap_or_else(PoisonError::into_inner).rate
    }
```

Also add the imports `use spectrum::...` and the rest, with `pub use` as listed in Tasks 2–3.

- [ ] **Step 4: Run the tests**

Run `cargo test -p tonearm-engine` and `cargo clippy -p tonearm-engine --all-targets -- -D warnings`.
Expected: pass.

- [ ] **Step 5: Commit**

```bash
git add crates/tonearm-engine/src/analysis/mod.rs
git commit -m "feat(engine): visualizer thread that analyses only what is subscribed

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: App commands

**Files:**
- Create: `apps/tonearm-app/src-tauri/src/visualizer.rs`
- Modify: `apps/tonearm-app/src-tauri/src/playback.rs` (`pub fn tap(&self) -> Arc<Tap>`), `apps/tonearm-app/src-tauri/src/lib.rs` (`mod visualizer;`, `AppState.visualizer`, register the commands)

**Interfaces:**
- Consumes: `Visualizer::start`, `Kinds` and `Frame` (Task 4), and `Player::tap()` (Task 1).
- Produces:
  - `visualizer_subscribe(kinds: Vec<String>, fps: u32, channel: Channel<FrameDto>) -> u64`, which returns the subscription id;
  - `visualizer_stop(id: u64)`;
  - JSON frames shaped as in the spec (camelCase, with absent parts omitted).

- [ ] **Step 1: Write the failing tests** (in `visualizer.rs`):

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kinds_and_ignores_unknown_names() {
        let k = kinds(&["spectrum".into(), "glow".into(), "sparkles".into()]);
        assert!(k.spectrum && k.glow && !k.meters && !k.scope && !k.stereo);
    }

    #[test]
    fn frames_serialise_only_the_subscribed_parts() {
        let f = Frame { glow: Some(GlowReading { loudness: 0.5, bass: 0.25 }), ..Frame::default() };
        let json = serde_json::to_value(FrameDto::from(f)).unwrap();
        assert_eq!(json, serde_json::json!({ "available": true, "glow": { "loudness": 0.5, "bass": 0.25 } }));
    }

    #[test]
    fn meter_readings_use_camel_case() {
        let m = MeterReading { rms: [-6.0; 2], peak: [-1.0; 2], peak_hold: [-1.0; 2], true_peak: -0.5, vu: [-8.0; 2], clips: 0 };
        let json = serde_json::to_value(FrameDto::from(Frame { meters: Some(m), ..Frame::default() })).unwrap();
        assert_eq!(json["meters"]["peakHold"], serde_json::json!([-1.0, -1.0]));
        assert_eq!(json["meters"]["truePeak"], serde_json::json!(-0.5));
    }
}
```

- [ ] **Step 2: Run them and see them fail**

Run `cargo test -p tonearm-app visualizer`. Expected: compile errors.

- [ ] **Step 3: Implement `visualizer.rs`**

```rust
//! Streams visualizer frames from the engine's output tap to the WebView.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use tauri::ipc::Channel;
use tonearm_engine::analysis::{Frame, GlowReading, Kinds, MeterReading, Visualizer};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetersDto {
    rms: [f32; 2],
    peak: [f32; 2],
    peak_hold: [f32; 2],
    true_peak: f32,
    vu: [f32; 2],
    clips: u32,
}

#[derive(Debug, Serialize)]
pub struct ScopeDto {
    left: Vec<f32>,
    right: Vec<f32>,
}

#[derive(Debug, Serialize)]
pub struct GlowDto {
    loudness: f32,
    bass: f32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameDto {
    available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    spectrum: Option<Vec<f32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    meters: Option<MetersDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope: Option<ScopeDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stereo: Option<Vec<f32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    glow: Option<GlowDto>,
}

impl From<Frame> for FrameDto {
    fn from(f: Frame) -> Self {
        Self {
            available: true,
            spectrum: f.spectrum.map(|b| b.to_vec()),
            meters: f.meters.map(|m: MeterReading| MetersDto {
                rms: m.rms, peak: m.peak, peak_hold: m.peak_hold, true_peak: m.true_peak, vu: m.vu, clips: m.clips,
            }),
            scope: f.scope.map(|(l, r)| ScopeDto { left: l.to_vec(), right: r.to_vec() }),
            stereo: f.stereo,
            glow: f.glow.map(|g: GlowReading| GlowDto { loudness: g.loudness, bass: g.bass }),
        }
    }
}

pub fn kinds(names: &[String]) -> Kinds {
    let mut k = Kinds::default();
    for n in names {
        match n.as_str() {
            "spectrum" => k.spectrum = true,
            "meters" => k.meters = true,
            "scope" => k.scope = true,
            "stereo" => k.stereo = true,
            "glow" => k.glow = true,
            _ => {}
        }
    }
    k
}

/// The one running subscription. A new one replaces it.
#[derive(Debug, Default)]
pub struct State {
    next: AtomicU64,
    current: Mutex<Option<(u64, Visualizer)>>,
}

#[tauri::command]
pub fn visualizer_subscribe(
    state: tauri::State<'_, crate::AppState>,
    kinds: Vec<String>,
    fps: u32,
    channel: Channel<FrameDto>,
) -> u64 {
    let tap = state.playback().tap();
    let id = state.visualizer.next.fetch_add(1, Ordering::AcqRel) + 1;
    let v = Visualizer::start(tap, self::kinds(&kinds), fps, move |f| channel.send(FrameDto::from(f)).is_ok());
    let old = state
        .visualizer
        .current
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .replace((id, v));
    drop(old); // joins the previous thread outside the lock
    id
}

/// Stops subscription `id`, unless a newer one already replaced it.
#[tauri::command]
pub fn visualizer_stop(state: tauri::State<'_, crate::AppState>, id: u64) {
    let mut current = state.visualizer.current.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if current.as_ref().is_some_and(|(c, _)| *c == id) {
        let old = current.take();
        drop(current);
        drop(old);
    }
}
```

Fix the test imports to `use tonearm_engine::analysis::{Frame, GlowReading, MeterReading};` as
needed. `Channel<FrameDto>` requires `FrameDto: Serialize`, which it is.

- [ ] **Step 4: Wire it up**
  - `playback.rs`, in `impl Playback`:

```rust
    /// The engine's output samples, for visualizers.
    pub fn tap(&self) -> std::sync::Arc<tonearm_engine::analysis::Tap> {
        self.player.tap()
    }
```

  - `lib.rs`:
    - add `mod visualizer;` next to the other `mod` lines;
    - add `visualizer: visualizer::State,` to `struct AppState`, and `visualizer: visualizer::State::default(),` where `AppState` is built (next to `direct: casting::Direct::default(),`);
    - add `visualizer::visualizer_subscribe, visualizer::visualizer_stop,` to `tauri::generate_handler![...]`.
  - If the app uses a capabilities or permissions file listing commands (`apps/tonearm-app/src-tauri/capabilities/*.json`), check whether other app commands are listed there. Add the two new ones only if they are.

- [ ] **Step 5: Run the tests**

Run `cargo test -p tonearm-app visualizer` and `cargo clippy --workspace --all-targets -- -D warnings`.
Expected: pass.

- [ ] **Step 6: Commit**

```bash
git add apps/tonearm-app/src-tauri/src
git commit -m "feat(app): stream visualizer frames to the interface

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 6: Design-system types, hub and settings

**Files:**
- Create: `ui/packages/design/src/visualizer/types.ts`, `hub.ts`, `settings.ts`, `simulated.ts`, `visualizer.test.ts`
- Modify: `ui/packages/design/src/materials.ts` (the `glow` field), `ui/packages/design/src/index.ts`

**Interfaces:**
- Produces:

```ts
// types.ts
export type VisualizerKind = "spectrum" | "meters" | "scope" | "stereo" | "glow";
export interface VisualizerMeters {
  rms: [number, number]; peak: [number, number]; peakHold: [number, number];
  truePeak: number; vu: [number, number]; clips: number;
}
export interface VisualizerFrame {
  available: boolean;
  spectrum?: number[];
  meters?: VisualizerMeters;
  scope?: { left: number[]; right: number[] };
  stereo?: number[];
  glow?: { loudness: number; bass: number };
}
export type VisualizerOpen = (
  kinds: VisualizerKind[], fps: number, onFrame: (f: VisualizerFrame) => void,
) => () => void;
export interface VisualizerSource {
  subscribe(kinds: VisualizerKind[], fps: number, onFrame: (f: VisualizerFrame) => void): () => void;
}
export type VisualizerMode = "spectrum" | "meters" | "scope";
export type VisualizerStyle =
  | "spectrum-bars" | "spectrum-curve" | "spectrum-segments"
  | "meters-bars" | "meters-needles" | "scope-waveform" | "scope-stereo";
export interface StyleInfo { id: VisualizerStyle; mode: VisualizerMode; label: string; kind: VisualizerKind }
export const VISUALIZER_MODES: readonly { id: VisualizerMode; label: string }[];
export const VISUALIZER_STYLES: readonly StyleInfo[];
export const METER_FLOOR_DB = -120;
export const SPECTRUM_FLOOR_DB = -90;
// hub.ts
export function createVisualizerHub(open: VisualizerOpen): VisualizerSource;
// settings.ts
export function useVisualizerSettings(): { mode: VisualizerMode; styles: Record<VisualizerMode, VisualizerStyle> };
export function updateVisualizerSettings(change: { mode?: VisualizerMode; style?: VisualizerStyle }): void;
// simulated.ts
export const simulatedVisualizer: VisualizerSource;
export function simulatedFrame(t: number, kinds: readonly VisualizerKind[]): VisualizerFrame;
// materials.ts
export type GlowLevel = "off" | "subtle" | "lively";   // Materials.glow, default "off"
```

- [ ] **Step 1: Write the failing tests** in `src/visualizer/visualizer.test.ts`:

```ts
import { afterEach, describe, expect, it, vi } from "vitest";
import { createVisualizerHub } from "./hub";
import { updateVisualizerSettings, readVisualizerSettings } from "./settings";
import { simulatedFrame } from "./simulated";
import type { VisualizerFrame, VisualizerKind } from "./types";

afterEach(() => localStorage.clear());

describe("visualizer hub", () => {
  it("opens one subscription with every consumer's kinds and the highest rate", () => {
    const calls: [VisualizerKind[], number][] = [];
    const closes: number[] = [];
    let emit: (f: VisualizerFrame) => void = () => {};
    const hub = createVisualizerHub((kinds, fps, onFrame) => {
      calls.push([kinds, fps]);
      emit = onFrame;
      const n = calls.length;
      return () => closes.push(n);
    });
    const a = vi.fn(), b = vi.fn();
    const offA = hub.subscribe(["glow"], 30, a);
    const offB = hub.subscribe(["spectrum"], 60, b);
    expect(calls.at(-1)).toEqual([["glow", "spectrum"], 60]);
    expect(closes).toEqual([1]);
    emit({ available: true, glow: { loudness: 1, bass: 1 } });
    expect(a).toHaveBeenCalledOnce();
    expect(b).toHaveBeenCalledOnce();
    offB();
    expect(calls.at(-1)).toEqual([["glow"], 30]);
    offA();
    expect(closes).toEqual([1, 2, 3]);
  });

  it("doesn't reopen when the set doesn't change", () => {
    const open = vi.fn(() => () => {});
    const hub = createVisualizerHub(open);
    const off1 = hub.subscribe(["glow"], 30, () => {});
    const off2 = hub.subscribe(["glow"], 30, () => {});
    expect(open).toHaveBeenCalledOnce();
    off1(); off2();
  });
});

describe("visualizer settings", () => {
  it("remembers the mode and each mode's style", () => {
    expect(readVisualizerSettings()).toEqual({
      mode: "spectrum",
      styles: { spectrum: "spectrum-bars", meters: "meters-bars", scope: "scope-waveform" },
    });
    updateVisualizerSettings({ style: "meters-needles" });
    updateVisualizerSettings({ style: "spectrum-curve" });
    updateVisualizerSettings({ mode: "meters" });
    const s = readVisualizerSettings();
    expect(s.mode).toBe("meters");
    expect(s.styles.meters).toBe("meters-needles");
    expect(s.styles.spectrum).toBe("spectrum-curve");
  });

  it("choosing a style also switches to its mode", () => {
    updateVisualizerSettings({ style: "scope-stereo" });
    expect(readVisualizerSettings().mode).toBe("scope");
  });

  it("ignores broken saved values", () => {
    localStorage.setItem("tonearm.visualizer", '{"mode":"lasers","styles":{"spectrum":"x"}}');
    expect(readVisualizerSettings().mode).toBe("spectrum");
    expect(readVisualizerSettings().styles.spectrum).toBe("spectrum-bars");
  });
});

describe("simulated frames", () => {
  it("contain only the asked parts, in range", () => {
    const f = simulatedFrame(1.2, ["spectrum", "glow"]);
    expect(f.spectrum).toHaveLength(64);
    expect(f.meters).toBeUndefined();
    expect(f.glow!.bass).toBeGreaterThanOrEqual(0);
    expect(f.glow!.bass).toBeLessThanOrEqual(1);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run `pnpm --filter @tonearm/design test -- visualizer`. Expected: the modules aren't found.

- [ ] **Step 3: Implement `types.ts`**

```ts
/** Visualizer frames as sent by the engine (`apps/tonearm-app/src-tauri/src/visualizer.rs`). */
export type VisualizerKind = "spectrum" | "meters" | "scope" | "stereo" | "glow";

export interface VisualizerMeters {
  /** dBFS per channel; −120 is silence. */
  rms: [number, number];
  peak: [number, number];
  peakHold: [number, number];
  truePeak: number;
  vu: [number, number];
  /** Samples at full scale in this frame. */
  clips: number;
}

export interface VisualizerFrame {
  available: boolean;
  /** 64 log-spaced bands from 20 Hz to 20 kHz, dB (−90 … 0). */
  spectrum?: number[];
  meters?: VisualizerMeters;
  /** 512 points per channel, −1 … 1, starting on a rising zero crossing. */
  scope?: { left: number[]; right: number[] };
  /** Interleaved L, R pairs, −1 … 1. */
  stereo?: number[];
  /** Raw loudness and bass, 0 … 1. */
  glow?: { loudness: number; bass: number };
}

export type VisualizerOpen = (
  kinds: VisualizerKind[],
  fps: number,
  onFrame: (frame: VisualizerFrame) => void,
) => () => void;

export interface VisualizerSource {
  subscribe(
    kinds: VisualizerKind[],
    fps: number,
    onFrame: (frame: VisualizerFrame) => void,
  ): () => void;
}

export type VisualizerMode = "spectrum" | "meters" | "scope";
export type VisualizerStyle =
  | "spectrum-bars"
  | "spectrum-curve"
  | "spectrum-segments"
  | "meters-bars"
  | "meters-needles"
  | "scope-waveform"
  | "scope-stereo";

export interface StyleInfo {
  id: VisualizerStyle;
  mode: VisualizerMode;
  label: string;
  kind: VisualizerKind;
}

export const VISUALIZER_MODES: readonly { id: VisualizerMode; label: string }[] = [
  { id: "spectrum", label: "Spectrum" },
  { id: "meters", label: "Meters" },
  { id: "scope", label: "Scope" },
];

export const VISUALIZER_STYLES: readonly StyleInfo[] = [
  { id: "spectrum-bars", mode: "spectrum", label: "Bars", kind: "spectrum" },
  { id: "spectrum-curve", mode: "spectrum", label: "Curve", kind: "spectrum" },
  { id: "spectrum-segments", mode: "spectrum", label: "Segments", kind: "spectrum" },
  { id: "meters-bars", mode: "meters", label: "Bars", kind: "meters" },
  { id: "meters-needles", mode: "meters", label: "Needles", kind: "meters" },
  { id: "scope-waveform", mode: "scope", label: "Waveform", kind: "scope" },
  { id: "scope-stereo", mode: "scope", label: "Stereo field", kind: "stereo" },
];

export const METER_FLOOR_DB = -120;
export const SPECTRUM_FLOOR_DB = -90;

export const styleInfo = (id: VisualizerStyle) =>
  VISUALIZER_STYLES.find((s) => s.id === id) ?? VISUALIZER_STYLES[0]!;
```

- [ ] **Step 4: Implement `hub.ts`**

```ts
import type { VisualizerFrame, VisualizerKind, VisualizerOpen, VisualizerSource } from "./types";

const ORDER: readonly VisualizerKind[] = ["glow", "meters", "scope", "spectrum", "stereo"];

/**
 * Merges every on-screen consumer into one engine subscription: the union of their kinds at the
 * highest frame rate any of them asks for. Reopens only when that set changes.
 */
export function createVisualizerHub(open: VisualizerOpen): VisualizerSource {
  interface Sub { kinds: VisualizerKind[]; fps: number; onFrame: (f: VisualizerFrame) => void }
  const subs = new Set<Sub>();
  let close: (() => void) | null = null;
  let key = "";
  const dispatch = (f: VisualizerFrame) => subs.forEach((s) => s.onFrame(f));
  function update() {
    const kinds = ORDER.filter((k) => [...subs].some((s) => s.kinds.includes(k)));
    const fps = Math.max(0, ...[...subs].map((s) => s.fps));
    const next = subs.size ? `${kinds.join()}@${fps}` : "";
    if (next === key) return;
    key = next;
    close?.();
    close = next ? open(kinds, fps, dispatch) : null;
  }
  return {
    subscribe(kinds, fps, onFrame) {
      const sub = { kinds, fps, onFrame };
      subs.add(sub);
      update();
      return () => {
        subs.delete(sub);
        update();
      };
    },
  };
}
```

- [ ] **Step 5: Implement `settings.ts`**

```ts
import { useSyncExternalStore } from "react";
import {
  VISUALIZER_MODES,
  VISUALIZER_STYLES,
  styleInfo,
  type VisualizerMode,
  type VisualizerStyle,
} from "./types";

const key = "tonearm.visualizer";

export interface VisualizerSettings {
  mode: VisualizerMode;
  styles: Record<VisualizerMode, VisualizerStyle>;
}

const defaults: VisualizerSettings = {
  mode: "spectrum",
  styles: { spectrum: "spectrum-bars", meters: "meters-bars", scope: "scope-waveform" },
};

function stored(): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function parse(raw: string | null): VisualizerSettings {
  try {
    const saved = JSON.parse(raw ?? "{}") as Partial<VisualizerSettings> | null;
    const mode = VISUALIZER_MODES.some((m) => m.id === saved?.mode) ? saved!.mode! : defaults.mode;
    const styles = { ...defaults.styles };
    for (const m of VISUALIZER_MODES) {
      const s = saved?.styles?.[m.id];
      if (VISUALIZER_STYLES.some((x) => x.id === s && x.mode === m.id)) styles[m.id] = s!;
    }
    return { mode, styles };
  } catch {
    return defaults;
  }
}

export const readVisualizerSettings = () => parse(stored());

// Re-parse only when the stored text changes, so the snapshot is stable between renders.
let raw: string | null | undefined;
let cached = defaults;
const listeners = new Set<() => void>();
function snapshot() {
  const r = stored();
  if (r !== raw) {
    raw = r;
    cached = parse(r);
  }
  return cached;
}

export function updateVisualizerSettings(change: { mode?: VisualizerMode; style?: VisualizerStyle }) {
  const base = readVisualizerSettings();
  const next: VisualizerSettings = { mode: change.mode ?? base.mode, styles: { ...base.styles } };
  if (change.style) {
    const info = styleInfo(change.style);
    next.styles[info.mode] = info.id;
    next.mode = info.mode;
  }
  try {
    localStorage.setItem(key, JSON.stringify(next));
  } catch {
    // Still works for this session without storage.
  }
  listeners.forEach((l) => l());
}

export function useVisualizerSettings(): VisualizerSettings {
  return useSyncExternalStore(
    (notify) => {
      listeners.add(notify);
      return () => listeners.delete(notify);
    },
    snapshot,
  );
}
```

- [ ] **Step 6: Implement `simulated.ts`**, using the same signal as the mockups:

```ts
import type { VisualizerFrame, VisualizerKind, VisualizerSource } from "./types";
import { createVisualizerHub } from "./hub";

const beat = (t: number) => Math.pow(Math.max(0, Math.sin(t * Math.PI * 4.2)), 8);
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
const toDb = (v: number) => (v <= 0 ? -120 : Math.max(-120, 20 * Math.log10(v)));

/** A deterministic music-like frame at time `t` seconds, for the gallery and tests. */
export function simulatedFrame(t: number, kinds: readonly VisualizerKind[]): VisualizerFrame {
  const b = beat(t);
  const f: VisualizerFrame = { available: true };
  if (kinds.includes("spectrum"))
    f.spectrum = Array.from({ length: 64 }, (_, i) => {
      const x = i / 63;
      const v = clamp(0.85 - x * 0.55 + b * Math.max(0, 0.5 - x * 2.2)
        + 0.18 * Math.sin(t * 3 + i * 0.7) * Math.sin(t * 1.3 + i * 0.23), 0.02, 1);
      return -90 + v * 90;
    });
  const level = clamp(0.5 + 0.35 * b + 0.05 * Math.sin(t * 7), 0, 1);
  if (kinds.includes("meters")) {
    const l = toDb(level), r = toDb(level * 0.94);
    f.meters = { rms: [l - 9, r - 9], peak: [l, r], peakHold: [Math.max(l, -1.5), Math.max(r, -1.8)],
      truePeak: Math.max(l, r) + 0.3, vu: [l - 11, r - 11], clips: level > 0.97 ? 1 : 0 };
  }
  if (kinds.includes("scope")) {
    const wave = (ph: number) => Array.from({ length: 512 }, (_, i) => {
      const x = (i / 512) * Math.PI * 8;
      return 0.55 * Math.sin(x + ph) * (0.6 + 0.4 * Math.sin(t * 2)) + 0.25 * Math.sin(x * 3.1 + t * 4 + ph);
    });
    f.scope = { left: wave(0), right: wave(0.5) };
  }
  if (kinds.includes("stereo"))
    f.stereo = Array.from({ length: 2048 }, (_, i) => {
      const k = Math.floor(i / 2), m = Math.sin(k * 0.37 + t * 9) * (0.6 + 0.3 * Math.sin(t * 3));
      const s = 0.35 * Math.sin(k * 1.7 + t * 5) * Math.abs(m);
      return i % 2 ? m - s : m + s;
    });
  if (kinds.includes("glow"))
    f.glow = { loudness: clamp(0.6 + 0.3 * Math.sin(t * 0.4) + 0.1 * b, 0, 1), bass: b };
  return f;
}

/** A frame source driven by `requestAnimationFrame`, throttled to the asked rate. */
export const simulatedVisualizer: VisualizerSource = createVisualizerHub((kinds, fps, onFrame) => {
  let raf = 0, last = 0;
  const start = performance.now();
  const tick = (now: number) => {
    if (now - last >= 1000 / fps - 1) {
      last = now;
      onFrame(simulatedFrame((now - start) / 1000, kinds));
    }
    raf = requestAnimationFrame(tick);
  };
  raf = requestAnimationFrame(tick);
  return () => cancelAnimationFrame(raf);
});
```

- [ ] **Step 7: Add `glow` to `materials.ts`**
  - `export type GlowLevel = "off" | "subtle" | "lively";` and `const glowLevels: readonly GlowLevel[] = ["off", "subtle", "lively"];`
  - In `interface Materials`, add `/** Glow behind the cover reacting to the music (off by default). */ glow: GlowLevel;`.
  - In `defaults`, add `glow: "off"`.
  - In `read()`, add `glow: glowLevels.includes(saved?.glow as GlowLevel) ? (saved?.glow as GlowLevel) : defaults.glow,`.

  Add to `src/components/materials.test.tsx`:

```tsx
import { act, renderHook } from "@testing-library/react";
import { initializeMaterials, updateMaterials, useMaterials } from "../materials";

it("keeps the cover glow off until chosen and remembers it", () => {
  localStorage.clear();
  initializeMaterials();
  const { result } = renderHook(() => useMaterials());
  expect(result.current.glow).toBe("off");
  act(() => updateMaterials({ glow: "lively" }));
  expect(result.current.glow).toBe("lively");
  expect(JSON.parse(localStorage.getItem("tonearm.materials")!).glow).toBe("lively");
  act(() => updateMaterials({ glow: "off" }));
});
```

  Merge the imports with the ones the file already has.

- [ ] **Step 8: Export.** In `src/index.ts`, add:

```ts
export * from "./visualizer/types";
export { createVisualizerHub } from "./visualizer/hub";
export { useVisualizerSettings, updateVisualizerSettings } from "./visualizer/settings";
export { simulatedVisualizer, simulatedFrame } from "./visualizer/simulated";
```

  Also add `type GlowLevel` to the existing materials export list.

- [ ] **Step 9: Run the tests**

Run `pnpm --filter @tonearm/design test && pnpm --filter @tonearm/design typecheck && pnpm lint`.
Expected: pass.

- [ ] **Step 10: Commit**

```bash
git add ui/packages/design/src
git commit -m "feat(design): visualizer frame types, hub, settings and simulated feed

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 7: Renderers

**Files:**
- Create: `ui/packages/design/src/visualizer/draw.ts`, `ui/packages/design/src/visualizer/draw.test.ts`

**Interfaces:**
- Consumes: `VisualizerFrame`, `VisualizerStyle`, the floors (Task 6).
- Produces:

```ts
export interface DrawColors { art: string; text: string; muted: string; line: string }  // CSS colours read from tokens
export interface DrawState { peaks: number[]; segmentPeaks: number[]; clipLit: number }   // persists between frames
export function newDrawState(): DrawState;
export function draw(style: VisualizerStyle, g: CanvasRenderingContext2D, w: number, h: number,
  frame: VisualizerFrame, colors: DrawColors, state: DrawState, dt: number): void;
export function readColors(el: Element): DrawColors;
export function dbToUnit(db: number, floor: number): number;   // 0 … 1
export function meterScale(db: number): number;              // meter bars: −60 dB → 0, 0 dB → 1
```

- [ ] **Step 1: Write the failing tests** in `draw.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { dbToUnit, draw, meterScale, newDrawState } from "./draw";
import { simulatedFrame } from "./simulated";
import { VISUALIZER_STYLES } from "./types";

/** Records every call and property write; enough of a 2D context for the renderers. */
function recorder() {
  const calls: string[] = [];
  const gradient = { addColorStop: () => {} };
  const g = new Proxy({} as Record<string, unknown>, {
    get: (_, p: string) =>
      p === "createLinearGradient" || p === "createRadialGradient"
        ? () => gradient
        : p === "measureText"
          ? () => ({ width: 10 })
          : (...a: unknown[]) => { calls.push(`${p}(${a.length})`); },
    set: (_, p: string) => { calls.push(`set ${p}`); return true; },
  });
  return { g: g as unknown as CanvasRenderingContext2D, calls };
}

const colors = { art: "rgb(236 150 98)", text: "rgb(240 235 228)", muted: "rgb(186 178 168)", line: "rgb(255 246 236 / 0.08)" };

describe("renderers", () => {
  it.each(VISUALIZER_STYLES.map((s) => s.id))("%s draws a frame", (style) => {
    const { g, calls } = recorder();
    const frame = simulatedFrame(0.5, ["spectrum", "meters", "scope", "stereo"]);
    draw(style, g, 300, 150, frame, colors, newDrawState(), 1 / 60);
    expect(calls.some((c) => c.startsWith("fill") || c.startsWith("stroke"))).toBe(true);
  });

  it("draws the resting state when a part is missing", () => {
    const { g } = recorder();
    for (const s of VISUALIZER_STYLES) expect(() => draw(s.id, g, 300, 150, { available: true }, colors, newDrawState(), 1 / 60)).not.toThrow();
  });

  it("bar peak marks fall slowly", () => {
    const { g } = recorder();
    const state = newDrawState();
    const loud = { available: true, spectrum: Array(64).fill(0) };
    const quiet = { available: true, spectrum: Array(64).fill(-90) };
    draw("spectrum-bars", g, 300, 150, loud, colors, state, 1 / 60);
    draw("spectrum-bars", g, 300, 150, quiet, colors, state, 1 / 60);
    expect(state.peaks[0]).toBeGreaterThan(0.95);
    expect(state.peaks[0]).toBeLessThan(1);
  });

  it("maps decibels onto the scales", () => {
    expect(dbToUnit(-90, -90)).toBe(0);
    expect(dbToUnit(0, -90)).toBe(1);
    expect(meterScale(-120)).toBe(0);
    expect(meterScale(0)).toBe(1);
    expect(meterScale(-20)).toBeCloseTo(0.5, 1);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run `pnpm --filter @tonearm/design test -- draw`. Expected: the module isn't found.

- [ ] **Step 3: Implement `draw.ts`**, porting the mockup renderers
(`.superpowers/brainstorm/*/content/visualizer-style.html`) to real data:

```ts
import { METER_FLOOR_DB, SPECTRUM_FLOOR_DB, type VisualizerFrame, type VisualizerStyle } from "./types";

export interface DrawColors { art: string; text: string; muted: string; line: string }
export interface DrawState { peaks: number[]; segmentPeaks: number[]; clipLit: number }

export const newDrawState = (): DrawState => ({ peaks: Array(64).fill(0), segmentPeaks: Array(32).fill(0), clipLit: 0 });

/** Peak marks fall this far per second (unit height). */
const PEAK_FALL = 0.35;
const SEGMENT_FALL = 9;

export const dbToUnit = (db: number, floor: number) => Math.min(1, Math.max(0, (db - floor) / -floor));

/** Meter bars: piecewise scale so the musical range (−20…0) gets half the width. */
export function meterScale(db: number) {
  if (db <= -60) return 0;
  if (db <= -20) return ((db + 60) / 40) * 0.5;
  return 0.5 + ((db + 20) / 20) * 0.5;
}

/** Reads token and art colours from the element's computed style. */
export function readColors(el: Element): DrawColors {
  const css = getComputedStyle(el);
  const v = (name: string, fallback: string) => css.getPropertyValue(name).trim() || fallback;
  return {
    art: v("--ta-art-vibrant", v("--ta-color-accent-default", "currentColor")),
    text: v("--ta-color-text-primary", "currentColor"),
    muted: v("--ta-color-text-secondary", "currentColor"),
    line: v("--ta-color-line-hairline", "transparent"),
  };
}

const withAlpha = (color: string, a: number) => `color-mix(in srgb, ${color} ${Math.round(a * 100)}%, transparent)`;

function pill(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  g.beginPath();
  g.roundRect(x, y, w, h, r);
  g.fill();
}

function spectrumUnits(frame: VisualizerFrame) {
  return (frame.spectrum ?? Array<number>(64).fill(SPECTRUM_FLOOR_DB)).map((d) => dbToUnit(d, SPECTRUM_FLOOR_DB));
}

function bars(g: CanvasRenderingContext2D, w: number, h: number, f: VisualizerFrame, c: DrawColors, s: DrawState, dt: number) {
  const u = spectrumUnits(f), n = u.length, gap = 2, bw = (w - gap * (n - 1)) / n;
  g.shadowColor = withAlpha(c.art, 0.55);
  g.shadowBlur = 10;
  u.forEach((v, i) => {
    const bh = Math.max(3, v * (h - 8));
    const grad = g.createLinearGradient(0, h, 0, h - bh);
    grad.addColorStop(0, withAlpha(c.art, 0.55));
    grad.addColorStop(1, c.art);
    g.fillStyle = grad;
    pill(g, i * (bw + gap), h - bh, bw, bh, bw / 2);
    s.peaks[i] = Math.max((s.peaks[i] ?? 0) - PEAK_FALL * dt, v);
  });
  g.shadowBlur = 0;
  g.fillStyle = withAlpha(c.text, 0.75);
  for (let i = 0; i < n; i++) pill(g, i * (bw + gap), h - (s.peaks[i] ?? 0) * (h - 8) - 5, bw, 2, 1);
}

function curve(g: CanvasRenderingContext2D, w: number, h: number, f: VisualizerFrame, c: DrawColors) {
  const u = spectrumUnits(f), n = u.length;
  const pt = (i: number) => [(i / (n - 1)) * w, h - (u[i] ?? 0) * (h - 8)] as const;
  g.strokeStyle = c.line;
  g.lineWidth = 1;
  for (const y of [0.25, 0.5, 0.75]) { g.beginPath(); g.moveTo(0, h * y); g.lineTo(w, h * y); g.stroke(); }
  const path = () => {
    g.beginPath();
    const [x0, y0] = pt(0);
    g.moveTo(x0, y0);
    for (let i = 1; i < n; i++) {
      const [px, py] = pt(i - 1), [x, y] = pt(i);
      g.quadraticCurveTo(px, py, (px + x) / 2, (py + y) / 2);
    }
    const [xn, yn] = pt(n - 1);
    g.lineTo(xn, yn);
  };
  path();
  g.lineTo(w, h); g.lineTo(0, h); g.closePath();
  const grad = g.createLinearGradient(0, 0, 0, h);
  grad.addColorStop(0, withAlpha(c.art, 0.45));
  grad.addColorStop(1, withAlpha(c.art, 0.02));
  g.fillStyle = grad;
  g.fill();
  path();
  g.strokeStyle = c.art; g.lineWidth = 2; g.shadowColor = withAlpha(c.art, 0.7); g.shadowBlur = 8;
  g.stroke();
  g.shadowBlur = 0;
}

function segments(g: CanvasRenderingContext2D, w: number, h: number, f: VisualizerFrame, c: DrawColors, s: DrawState, dt: number) {
  const u = spectrumUnits(f), cols = 32, gap = 3, bw = (w - gap * (cols - 1)) / cols, segs = 18, sh = (h - 4) / segs;
  for (let i = 0; i < cols; i++) {
    const v = Math.max(u[i * 2] ?? 0, u[i * 2 + 1] ?? 0), lit = Math.round(v * segs);
    s.segmentPeaks[i] = Math.max((s.segmentPeaks[i] ?? 0) - SEGMENT_FALL * dt, lit);
    const peak = Math.round(s.segmentPeaks[i] ?? 0) - 1;
    for (let k = 0; k < segs; k++) {
      g.fillStyle = k < lit ? withAlpha(c.art, 0.35 + (0.65 * k) / segs) : k === peak ? withAlpha(c.text, 0.7) : withAlpha(c.text, 0.05);
      g.fillRect(i * (bw + gap), h - (k + 1) * sh, bw, sh - 2);
    }
  }
}

function meterBars(g: CanvasRenderingContext2D, w: number, h: number, f: VisualizerFrame, c: DrawColors, s: DrawState, dt: number) {
  const m = f.meters;
  const x0 = 18, x1 = w - 46, bh = Math.min(16, h / 6), mid = h / 2;
  g.font = "11px var(--ta-font-mono, ui-monospace), monospace";
  (["L", "R"] as const).forEach((label, ch) => {
    const y = ch === 0 ? mid - bh - 6 : mid + 6;
    g.fillStyle = c.muted; g.fillText(label, 2, y + bh - 4);
    g.fillStyle = withAlpha(c.text, 0.06); pill(g, x0, y, x1 - x0, bh, bh / 2);
    const v = meterScale(m?.peak[ch] ?? METER_FLOOR_DB);
    const grad = g.createLinearGradient(x0, 0, x1, 0);
    grad.addColorStop(0, withAlpha(c.art, 0.5)); grad.addColorStop(1, c.art);
    g.fillStyle = grad; g.shadowColor = withAlpha(c.art, 0.6); g.shadowBlur = 10;
    if (v > 0) pill(g, x0, y, (x1 - x0) * v, bh, bh / 2);
    g.shadowBlur = 0;
    g.fillStyle = withAlpha(c.text, 0.85);
    g.fillRect(x0 + (x1 - x0) * meterScale(m?.peakHold[ch] ?? METER_FLOOR_DB) - 1, y, 2, bh);
  });
  g.fillStyle = c.muted;
  for (const db of [-40, -20, -10, -3, 0]) g.fillText(String(db), x0 + (x1 - x0) * meterScale(db) - 8, mid + bh + 24);
  s.clipLit = (m?.clips ?? 0) > 0 ? 1.5 : Math.max(0, s.clipLit - dt);
  g.fillStyle = s.clipLit > 0 ? c.text : withAlpha(c.text, 0.3);
  g.fillText("Clip", x1 + 12, mid + 4);
}

function needles(g: CanvasRenderingContext2D, w: number, h: number, f: VisualizerFrame, c: DrawColors) {
  const mw = (w - 12) / 2;
  (["L", "R"] as const).forEach((label, ch) => {
    const x = ch * (mw + 12);
    g.fillStyle = withAlpha(c.text, 0.05);
    g.beginPath(); g.roundRect(x, 6, mw, h - 12, 10); g.fill();
    const cx = x + mw / 2, cy = h - 14, r = Math.min(mw * 0.48, h - 30);
    g.strokeStyle = withAlpha(c.text, 0.35); g.lineWidth = 1.5;
    g.beginPath(); g.arc(cx, cy, r, Math.PI * 1.2, Math.PI * 1.8); g.stroke();
    g.strokeStyle = c.art; g.lineWidth = 3;
    g.beginPath(); g.arc(cx, cy, r, Math.PI * 1.68, Math.PI * 1.8); g.stroke();
    // 0 VU = −18 dBFS; the dial shows −20 … +3 VU.
    const vu = (f.meters?.vu[ch] ?? METER_FLOOR_DB) + 18;
    const a = Math.PI * (1.2 + 0.6 * Math.min(1, Math.max(0, (vu + 20) / 23)));
    g.strokeStyle = c.text; g.lineWidth = 2; g.shadowColor = withAlpha(c.art, 0.8); g.shadowBlur = 8;
    g.beginPath(); g.moveTo(cx, cy); g.lineTo(cx + Math.cos(a) * (r + 2), cy + Math.sin(a) * (r + 2)); g.stroke();
    g.shadowBlur = 0;
    g.fillStyle = c.muted; g.font = "11px var(--ta-font-mono, ui-monospace), monospace";
    g.fillText(`${label} · VU`, x + 10, 22);
  });
}

function waveform(g: CanvasRenderingContext2D, w: number, h: number, f: VisualizerFrame, c: DrawColors) {
  g.strokeStyle = c.line; g.lineWidth = 1;
  g.beginPath(); g.moveTo(0, h / 2); g.lineTo(w, h / 2); g.stroke();
  const flat = Array<number>(512).fill(0);
  const lines: [number[], string][] = [[f.scope?.right ?? flat, withAlpha(c.text, 0.55)], [f.scope?.left ?? flat, c.art]];
  for (const [pts, color] of lines) {
    g.strokeStyle = color; g.lineWidth = 1.6; g.shadowColor = withAlpha(c.art, 0.6); g.shadowBlur = 6;
    g.beginPath();
    pts.forEach((v, i) => { const x = (i / (pts.length - 1)) * w, y = h / 2 - v * h * 0.42; if (i) g.lineTo(x, y); else g.moveTo(x, y); });
    g.stroke();
  }
  g.shadowBlur = 0;
}

function stereoField(g: CanvasRenderingContext2D, w: number, h: number, f: VisualizerFrame, c: DrawColors) {
  const cx = w / 2, cy = h / 2, r = h * 0.45;
  g.strokeStyle = c.line; g.lineWidth = 1;
  g.beginPath(); g.moveTo(cx, cy - r); g.lineTo(cx, cy + r); g.moveTo(cx - r, cy); g.lineTo(cx + r, cy); g.stroke();
  g.fillStyle = c.muted; g.font = "10px var(--ta-font-mono, ui-monospace), monospace";
  g.fillText("M", cx + 4, cy - r + 10); g.fillText("S", cx + r - 10, cy - 4);
  g.fillStyle = withAlpha(c.art, 0.7);
  const p = f.stereo ?? [];
  for (let i = 0; i + 1 < p.length; i += 2) {
    const l = p[i] ?? 0, rr = p[i + 1] ?? 0;
    const mid = (l + rr) / Math.SQRT2, side = (l - rr) / Math.SQRT2;
    g.fillRect(cx + side * r, cy - mid * r, 1.6, 1.6);
  }
}

/** Draws one frame. The caller clears the canvas first (the stereo field draws a fading trail itself). */
export function draw(style: VisualizerStyle, g: CanvasRenderingContext2D, w: number, h: number,
  frame: VisualizerFrame, colors: DrawColors, state: DrawState, dt: number) {
  switch (style) {
    case "spectrum-bars": return bars(g, w, h, frame, colors, state, dt);
    case "spectrum-curve": return curve(g, w, h, frame, colors);
    case "spectrum-segments": return segments(g, w, h, frame, colors, state, dt);
    case "meters-bars": return meterBars(g, w, h, frame, colors, state, dt);
    case "meters-needles": return needles(g, w, h, frame, colors);
    case "scope-waveform": return waveform(g, w, h, frame, colors);
    case "scope-stereo": return stereoField(g, w, h, frame, colors);
  }
}
```

`meterScale(-20)` is 0.5, and the test checks it with `toBeCloseTo(0.5, 1)`. `color-mix()` is
supported by WebKitGTK 2.40+, Android System WebView 111+ and Chromium; the app already uses
`color-mix` in its CSS.

- [ ] **Step 4: Run the tests**

Run `pnpm --filter @tonearm/design test -- draw && pnpm --filter @tonearm/design typecheck`.
Expected: pass.

- [ ] **Step 5: Commit**

```bash
git add ui/packages/design/src/visualizer/draw.ts ui/packages/design/src/visualizer/draw.test.ts
git commit -m "feat(design): seven visualizer renderers

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 8: `Visualizer` component

**Files:**
- Create: `ui/packages/design/src/visualizer/Visualizer.tsx`, `ui/packages/design/src/visualizer/Visualizer.test.tsx`
- Modify: `ui/packages/design/src/styles/components.css` (add a `/* ---------- Visualizer ---------- */` block), `src/index.ts` (`export * from "./visualizer/Visualizer";`)

**Interfaces:**
- Consumes: Tasks 6–7.
- Produces:

```ts
export interface VisualizerProps {
  /** null: unavailable (casting). */
  source: VisualizerSource | null;
  /** inline: switch and chips (desktop). menu: one menu plus swipe (phones). */
  pickers: "inline" | "menu";
  /** Frames per second at normal motion. */
  fps?: number;          // default 60
  /** Paused rendering, e.g. a hidden face. */
  active?: boolean;      // default true
}
export function Visualizer(props: VisualizerProps): JSX.Element;
export function useReducedMotion(): boolean;
export function meterReadout(m: VisualizerMeters | undefined): string;
```

- [ ] **Step 1: Write the failing tests** in `Visualizer.test.tsx`:

```tsx
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Visualizer, meterReadout } from "./Visualizer";
import type { VisualizerFrame, VisualizerKind, VisualizerSource } from "./types";

function fakeSource() {
  const subs: { kinds: VisualizerKind[]; fps: number; onFrame: (f: VisualizerFrame) => void }[] = [];
  const source: VisualizerSource = {
    subscribe(kinds, fps, onFrame) {
      const s = { kinds, fps, onFrame };
      subs.push(s);
      return () => subs.splice(subs.indexOf(s), 1);
    },
  };
  return { source, subs };
}

beforeEach(() => {
  HTMLCanvasElement.prototype.getContext = vi.fn(() => new Proxy({}, { get: () => () => ({ addColorStop() {} }), set: () => true })) as never;
});
afterEach(() => { cleanup(); localStorage.clear(); });

describe("Visualizer", () => {
  it("subscribes to the current style's data only", () => {
    const { source, subs } = fakeSource();
    render(<Visualizer source={source} pickers="inline" />);
    expect(subs).toHaveLength(1);
    expect(subs[0]!.kinds).toEqual(["spectrum"]);
    expect(subs[0]!.fps).toBe(60);
  });

  it("switches mode and remembers each mode's style (inline pickers)", async () => {
    const { source, subs } = fakeSource();
    const user = userEvent.setup();
    render(<Visualizer source={source} pickers="inline" />);
    await user.click(screen.getByRole("radio", { name: "Meters" }));
    await user.click(screen.getByRole("radio", { name: "Needles" }));
    expect(subs[0]!.kinds).toEqual(["meters"]);
    await user.click(screen.getByRole("radio", { name: "Spectrum" }));
    await user.click(screen.getByRole("radio", { name: "Meters" }));
    expect(screen.getByRole("radio", { name: "Needles" })).toBeChecked();
  });

  it("offers all seven styles in one menu on phones", async () => {
    const { source, subs } = fakeSource();
    const user = userEvent.setup();
    render(<Visualizer source={source} pickers="menu" />);
    await user.click(screen.getByRole("button", { name: /Visualizer style: Spectrum, Bars/ }));
    expect(screen.getAllByRole("menuitemradio")).toHaveLength(7);
    await user.click(screen.getByRole("menuitemradio", { name: "Stereo field" }));
    expect(subs[0]!.kinds).toEqual(["stereo"]);
  });

  it("explains when it's unavailable and subscribes to nothing", () => {
    render(<Visualizer source={null} pickers="inline" />);
    expect(screen.getByText("Not available while casting")).toBeInTheDocument();
  });

  it("stops while inactive", () => {
    const { source, subs } = fakeSource();
    const { rerender } = render(<Visualizer source={source} pickers="menu" active={false} />);
    expect(subs).toHaveLength(0);
    rerender(<Visualizer source={source} pickers="menu" active />);
    expect(subs).toHaveLength(1);
  });

  it("gives meters a text readout", async () => {
    const { source, subs } = fakeSource();
    localStorage.setItem("tonearm.visualizer", JSON.stringify({ mode: "meters", styles: {} }));
    vi.useFakeTimers();
    render(<Visualizer source={source} pickers="inline" />);
    act(() => subs[0]!.onFrame({ available: true, meters: { rms: [-20, -20], peak: [-6.2, -5.9], peakHold: [-6, -5], truePeak: -0.4, vu: [-20, -20], clips: 0 } }));
    act(() => { vi.advanceTimersByTime(600); });
    expect(screen.getByText("L −6.2 dB, R −5.9 dB, true peak −0.4 dB")).toBeInTheDocument();
    vi.useRealTimers();
  });

  it("formats silence as minus infinity", () => {
    expect(meterReadout(undefined)).toBe("No signal");
    expect(meterReadout({ rms: [-120, -120], peak: [-120, -120], peakHold: [-120, -120], truePeak: -120, vu: [-120, -120], clips: 0 }))
      .toBe("L −∞ dB, R −∞ dB, true peak −∞ dB");
  });

  it("swipes to the next style on phones", () => {
    const { source, subs } = fakeSource();
    render(<Visualizer source={source} pickers="menu" />);
    const canvas = screen.getByTestId("visualizer-canvas").parentElement!;
    fireEvent.pointerDown(canvas, { pointerId: 1, isPrimary: true, clientX: 200, clientY: 50, pointerType: "touch" });
    fireEvent.pointerMove(canvas, { pointerId: 1, clientX: 60, clientY: 52, pointerType: "touch" });
    fireEvent.pointerUp(canvas, { pointerId: 1, clientX: 60, clientY: 52, pointerType: "touch" });
    expect(screen.getByRole("button", { name: /Spectrum, Curve/ })).toBeInTheDocument();
    expect(subs[0]!.kinds).toEqual(["spectrum"]);
  });
});
```

`toBeInTheDocument` and `toBeChecked` need `@testing-library/jest-dom`. If
`ui/packages/design` doesn't set it up (check the existing tests), use
`expect(screen.getByText(...)).toBeTruthy()` and `expect((el as HTMLInputElement).checked).toBe(true)`
instead. Check `useSwipe`'s threshold in `src/useSwipe.ts`, and change the swipe test's
distances and pointer fields to match what the existing swipe tests in `views.test.tsx` use.

- [ ] **Step 2: Run them and see them fail**

Run `pnpm --filter @tonearm/design test -- Visualizer`. Expected: the module isn't found.

- [ ] **Step 3: Implement `Visualizer.tsx`**

```tsx
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { ChevronDown } from "lucide-react";
import { useSwipe } from "../useSwipe";
import { cx } from "../util";
import { draw, newDrawState, readColors } from "./draw";
import { updateVisualizerSettings, useVisualizerSettings } from "./settings";
import {
  METER_FLOOR_DB, VISUALIZER_MODES, VISUALIZER_STYLES, styleInfo,
  type VisualizerFrame, type VisualizerMeters, type VisualizerSource,
} from "./types";

const motionQuery = "(prefers-reduced-motion: reduce)";
export function useReducedMotion() {
  return useSyncExternalStore(
    (notify) => {
      const m = window.matchMedia?.(motionQuery);
      m?.addEventListener("change", notify);
      return () => m?.removeEventListener("change", notify);
    },
    () => !!window.matchMedia?.(motionQuery).matches,
  );
}

const pageVisible = () => typeof document === "undefined" || document.visibilityState !== "hidden";
function usePageVisible() {
  return useSyncExternalStore(
    (notify) => { document.addEventListener("visibilitychange", notify); return () => document.removeEventListener("visibilitychange", notify); },
    pageVisible,
  );
}

const dbText = (db: number) => (db <= METER_FLOOR_DB ? "−∞" : db.toFixed(1).replace("-", "−"));
export function meterReadout(m: VisualizerMeters | undefined) {
  if (!m) return "No signal";
  return `L ${dbText(m.peak[0])} dB, R ${dbText(m.peak[1])} dB, true peak ${dbText(m.truePeak)} dB`;
}

export interface VisualizerProps {
  source: VisualizerSource | null;
  pickers: "inline" | "menu";
  fps?: number;
  active?: boolean;
}

/** Spectrum, meters and scope, drawn from the engine's output. */
export function Visualizer({ source, pickers, fps = 60, active = true }: VisualizerProps) {
  const { mode, styles } = useVisualizerSettings();
  const style = styles[mode];
  const info = styleInfo(style);
  const reduced = useReducedMotion();
  const visible = usePageVisible();
  const canvas = useRef<HTMLCanvasElement>(null);
  const latest = useRef<VisualizerFrame>({ available: true });
  const [readout, setReadout] = useState<string>(meterReadout(undefined));
  const [menuOpen, setMenuOpen] = useState(false);
  const running = !!source && active && visible;
  const rate = reduced ? 4 : fps;

  useEffect(() => {
    if (!running || !source) return;
    latest.current = { available: true };
    return source.subscribe([info.kind], rate, (f) => { latest.current = f; });
  }, [running, source, info.kind, rate]);

  // Text readout for meters, twice a second.
  useEffect(() => {
    if (!running || mode !== "meters") return;
    const t = setInterval(() => setReadout(meterReadout(latest.current.meters)), 500);
    return () => clearInterval(t);
  }, [running, mode]);

  useEffect(() => {
    const el = canvas.current;
    const g = el?.getContext("2d");
    if (!el || !g || !running) return;
    const state = newDrawState();
    let colors = readColors(el);
    let raf = 0, last = performance.now(), lastColors = last;
    const frame = (now: number) => {
      const dt = Math.min(0.1, (now - last) / 1000);
      last = now;
      if (now - lastColors > 1000) { colors = readColors(el); lastColors = now; }
      const ratio = window.devicePixelRatio || 1;
      const w = el.clientWidth, h = el.clientHeight;
      if (el.width !== Math.round(w * ratio) || el.height !== Math.round(h * ratio)) {
        el.width = Math.round(w * ratio); el.height = Math.round(h * ratio);
      }
      g.setTransform(ratio, 0, 0, ratio, 0, 0);
      if (style === "scope-stereo") {
        // A short trail: fade the previous dots instead of clearing.
        g.globalCompositeOperation = "destination-out";
        g.fillStyle = "rgb(0 0 0 / 0.35)";
        g.fillRect(0, 0, w, h);
        g.globalCompositeOperation = "source-over";
      } else g.clearRect(0, 0, w, h);
      draw(style, g, w, h, latest.current, colors, state, dt);
      raf = requestAnimationFrame(frame);
    };
    raf = requestAnimationFrame(frame);
    return () => cancelAnimationFrame(raf);
  }, [running, style]);

  const order = VISUALIZER_STYLES.map((s) => s.id);
  const step = (d: number) => updateVisualizerSettings({ style: order[(order.indexOf(style) + d + order.length) % order.length]! });
  const swipe = useSwipe(pickers === "menu" ? { left: () => step(1), right: () => step(-1) } : {});

  if (!source)
    return (
      <div className="ta-visualizer" data-pickers={pickers}>
        <p className="ta-visualizer__unavailable ta-secondary">Not available while casting</p>
      </div>
    );

  const modeName = VISUALIZER_MODES.find((m) => m.id === mode)!.label;
  return (
    <div className="ta-visualizer" data-pickers={pickers}>
      {pickers === "inline" ? (
        <div className="ta-visualizer__pickers">
          <div role="radiogroup" aria-label="Visualizer" className="ta-visualizer__modes">
            {VISUALIZER_MODES.map((m) => (
              <label key={m.id} className="ta-visualizer__mode" data-on={m.id === mode || undefined}>
                <input type="radio" name="ta-visualizer-mode" checked={m.id === mode}
                  onChange={() => updateVisualizerSettings({ mode: m.id })} />
                {m.label}
              </label>
            ))}
          </div>
          <div role="radiogroup" aria-label={`${modeName} style`} className="ta-visualizer__styles">
            {VISUALIZER_STYLES.filter((s) => s.mode === mode).map((s) => (
              <label key={s.id} className="ta-visualizer__chip" data-on={s.id === style || undefined}>
                <input type="radio" name="ta-visualizer-style" checked={s.id === style}
                  onChange={() => updateVisualizerSettings({ style: s.id })} />
                {s.label}
              </label>
            ))}
          </div>
        </div>
      ) : (
        <div className="ta-visualizer__menu">
          <button type="button" className="ta-visualizer__menu-button" aria-haspopup="menu" aria-expanded={menuOpen}
            aria-label={`Visualizer style: ${modeName}, ${info.label}`} onClick={() => setMenuOpen((o) => !o)}>
            {info.label} <ChevronDown size={14} aria-hidden="true" />
          </button>
          {menuOpen && (
            <div role="menu" className="ta-visualizer__list">
              {VISUALIZER_MODES.map((m) => (
                <div role="group" aria-label={m.label} key={m.id}>
                  <span className="ta-label" aria-hidden="true">{m.label}</span>
                  {VISUALIZER_STYLES.filter((s) => s.mode === m.id).map((s) => (
                    <button key={s.id} type="button" role="menuitemradio" aria-checked={s.id === style}
                      onClick={() => { updateVisualizerSettings({ style: s.id }); setMenuOpen(false); }}>
                      {s.label}
                    </button>
                  ))}
                </div>
              ))}
            </div>
          )}
        </div>
      )}
      <div className={cx("ta-visualizer__stage")} {...swipe}>
        <canvas ref={canvas} className="ta-visualizer__canvas" data-testid="visualizer-canvas" aria-hidden="true" />
      </div>
      {mode === "meters" && <p className="ta-visualizer__readout ta-data" aria-live="off">{readout}</p>}
    </div>
  );
}
```

The radio inputs are visually hidden with CSS but stay focusable, so the arrow keys move between
modes. Add the CSS:

```css
/* ---------- Visualizer ---------- */
.ta-visualizer { position: relative; display: grid; grid-template-rows: auto 1fr auto; gap: var(--ta-space-3); block-size: 100%; min-block-size: 0; }
.ta-visualizer__pickers { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: var(--ta-space-2); }
.ta-visualizer__modes { display: inline-flex; gap: 2px; padding: 3px; border-radius: var(--ta-radius-pill); background: var(--ta-color-base-well); }
.ta-visualizer__mode, .ta-visualizer__chip { position: relative; cursor: pointer; padding: var(--ta-space-1) var(--ta-space-3); border-radius: var(--ta-radius-pill); color: var(--ta-color-text-secondary); font-size: var(--ta-font-size-sm); }
.ta-visualizer__mode[data-on] { background: var(--ta-color-line-strong); color: var(--ta-color-text-primary); }
.ta-visualizer__styles { display: flex; gap: var(--ta-space-2); }
.ta-visualizer__chip { box-shadow: inset 0 0 0 1px var(--ta-color-line-strong); }
.ta-visualizer__chip[data-on] { box-shadow: inset 0 0 0 1px var(--ta-color-accent-default); background: var(--ta-color-accent-wash); color: var(--ta-color-accent-strong); }
.ta-visualizer__mode input, .ta-visualizer__chip input { position: absolute; opacity: 0; inset: 0; margin: 0; cursor: inherit; }
.ta-visualizer__mode:has(input:focus-visible), .ta-visualizer__chip:has(input:focus-visible) { outline: 2px solid var(--ta-color-accent-default); outline-offset: 2px; }
.ta-visualizer__stage { position: relative; min-block-size: 0; touch-action: pan-y; }
.ta-visualizer__canvas { inline-size: 100%; block-size: 100%; display: block; }
.ta-visualizer[data-pickers="menu"] { grid-template-rows: 1fr auto; }
.ta-visualizer__menu { position: absolute; inset-block-start: var(--ta-space-2); inset-inline-end: var(--ta-space-2); z-index: 1; }
.ta-visualizer__menu-button { display: inline-flex; align-items: center; gap: var(--ta-space-1); padding: var(--ta-space-1) var(--ta-space-3); border-radius: var(--ta-radius-pill); background: var(--ta-color-line-hairline); color: var(--ta-color-text-primary); font-size: var(--ta-font-size-sm); }
.ta-visualizer__list { position: absolute; inset-inline-end: 0; margin-block-start: var(--ta-space-1); min-inline-size: 11rem; padding: var(--ta-space-2); border-radius: var(--ta-radius-md); background: var(--ta-color-base-plinth-raised); box-shadow: 0 12px 32px -12px var(--ta-color-shadow-strong); }
.ta-visualizer__list button { display: block; inline-size: 100%; text-align: start; padding: var(--ta-space-1) var(--ta-space-2); border-radius: var(--ta-radius-sm); color: var(--ta-color-text-secondary); }
.ta-visualizer__list button[aria-checked="true"] { background: var(--ta-color-accent-wash); color: var(--ta-color-accent-strong); }
.ta-visualizer__list .ta-label { display: block; padding: var(--ta-space-2) var(--ta-space-2) var(--ta-space-1); }
.ta-visualizer__readout { margin: 0; color: var(--ta-color-text-secondary); font-size: var(--ta-font-size-sm); }
.ta-visualizer__unavailable { margin: auto; }
```

Before using them, confirm each variable name exists in `src/generated/tokens.css`
(`grep -o -- '--ta-[a-z-]*' src/generated/tokens.css | sort -u`). Replace any that differ
(for example `--ta-font-size-sm` or `--ta-radius-pill`) with the nearest real token; never add
raw values for colours.

- [ ] **Step 4: Run the tests**

Run `pnpm --filter @tonearm/design test && pnpm --filter @tonearm/design typecheck && pnpm lint`.
Expected: pass.

- [ ] **Step 5: Commit**

```bash
git add ui/packages/design/src
git commit -m "feat(design): Visualizer with inline and menu pickers

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 9: Reactive glow and the setting

**Files:**
- Create: `ui/packages/design/src/visualizer/glow.ts`, `ui/packages/design/src/visualizer/glow.test.ts`
- Modify: `ui/packages/design/src/components/MaterialSettings.tsx`, `src/styles/components.css`, `src/index.ts`

**Interfaces:**
- Consumes: `GlowLevel` (Task 6), `VisualizerSource`, `useReducedMotion` (Task 8).
- Produces:

```ts
export interface GlowShape { opacity: number; scale: number; drift: number }
export interface GlowMemory { env: number; bass: number; soft: number }
export const restingGlow: GlowShape; // { opacity: 0.55, scale: 1, drift: 1 }
export function shapeGlow(level: "subtle" | "lively", mem: GlowMemory, input: { loudness: number; bass: number }, dt: number): GlowShape;
export function useReactiveGlow(target: RefObject<HTMLElement | null>, source: VisualizerSource | null | undefined, fps?: number): void;
```

- [ ] **Step 1: Write the failing tests** in `glow.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { restingGlow, shapeGlow } from "./glow";

const run = (level: "subtle" | "lively", inputs: { loudness: number; bass: number }[], dt = 1 / 60) => {
  const mem = { env: 0.6, bass: 0, soft: 0 };
  return inputs.map((i) => shapeGlow(level, mem, i, dt));
};

describe("glow shaping", () => {
  it("rests at the normal glow with no music", () => {
    for (const level of ["lively", "subtle"] as const) {
      const [s] = run(level, [{ loudness: 0, bass: 0 }], 10);
      expect(s!.scale).toBeCloseTo(restingGlow.scale, 2);
      expect(s!.opacity).toBeCloseTo(restingGlow.opacity, 2);
    }
  });

  it("lively pulses harder than subtle on a kick", () => {
    const kick = [{ loudness: 0.7, bass: 1 }];
    const [l] = run("lively", kick), [s] = run("subtle", kick);
    expect(l!.scale - 1).toBeGreaterThan(2 * (s!.scale - 1));
  });

  it("subtle falls off gently after a kick", () => {
    const frames = [{ loudness: 0.7, bass: 1 }, ...Array(15).fill({ loudness: 0.7, bass: 0 })];
    const lively = run("lively", frames), subtle = run("subtle", frames);
    // After a quarter second subtle keeps a larger share of its peak than lively.
    const share = (xs: { scale: number }[]) => (xs[15]!.scale - 1) / Math.max(...xs.map((x) => x.scale - 1));
    expect(share(subtle)).toBeGreaterThan(share(lively));
  });

  it("only lively speeds up the colour drift", () => {
    const loud = Array(60).fill({ loudness: 1, bass: 0.2 });
    expect(run("lively", loud).at(-1)!.drift).toBeGreaterThan(1.5);
    expect(run("subtle", loud).at(-1)!.drift).toBe(1);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run `pnpm --filter @tonearm/design test -- glow`. Expected: the module isn't found.

- [ ] **Step 3: Implement `glow.ts`**, using the numbers the user approved in the mockup:

```ts
import { useEffect, type RefObject } from "react";
import { useMaterials } from "../materials";
import type { VisualizerSource } from "./types";
import { useReducedMotion } from "./Visualizer";

export interface GlowShape { opacity: number; scale: number; drift: number }
export interface GlowMemory { env: number; bass: number; soft: number }
export const restingGlow: GlowShape = { opacity: 0.55, scale: 1, drift: 1 };

/** Turns raw loudness and bass into the cover glow. Numbers match the approved mockups. */
export function shapeGlow(level: "subtle" | "lively", mem: GlowMemory, input: { loudness: number; bass: number }, dt: number): GlowShape {
  // Loudness envelope (~0.3 s), shared.
  mem.env += (input.loudness - mem.env) * Math.min(1, dt / 0.3);
  if (level === "lively") {
    // Kicks jump up and decay by 12% per 60 Hz frame.
    mem.bass = Math.max(input.bass, mem.bass * Math.pow(0.88, dt * 60));
    return {
      opacity: Math.min(1, 0.55 + 0.28 * mem.env + 0.28 * mem.bass),
      scale: 1 + 0.16 * mem.bass + 0.04 * mem.env,
      drift: 1 + 1.5 * mem.env,
    };
  }
  // Subtle: the same beat at half size, soft rise (0.09 s) and long fall (0.45 s).
  const target = input.bass * 0.8 + mem.env * 0.2;
  mem.soft += (target - mem.soft) * Math.min(1, dt / (target > mem.soft ? 0.09 : 0.45));
  return {
    opacity: Math.min(1, 0.55 + 0.14 * mem.env + 0.16 * mem.soft),
    scale: 1 + 0.08 * mem.soft + 0.03 * mem.env,
    drift: 1,
  };
}

/**
 * Drives the cover glow on `target` with the music: writes `--ta-glow-opacity` and
 * `--ta-glow-scale`, and speeds up the Now Playing colour fields for Lively.
 */
export function useReactiveGlow(target: RefObject<HTMLElement | null>, source: VisualizerSource | null | undefined, fps = 60) {
  const { glow } = useMaterials();
  const reduced = useReducedMotion();
  useEffect(() => {
    const el = target.current;
    if (!el || !source || glow === "off" || reduced) return;
    const mem: GlowMemory = { env: 0, bass: 0, soft: 0 };
    let input = { loudness: 0, bass: 0 }, last = performance.now(), raf = 0, drift = 1;
    const off = source.subscribe(["glow"], Math.min(fps, 60), (f) => { if (f.glow) input = f.glow; });
    const tick = (now: number) => {
      const s = shapeGlow(glow, mem, input, Math.min(0.1, (now - last) / 1000));
      last = now;
      el.style.setProperty("--ta-glow-opacity", s.opacity.toFixed(3));
      el.style.setProperty("--ta-glow-scale", s.scale.toFixed(3));
      if (Math.abs(s.drift - drift) > 0.05) {
        drift = s.drift;
        el.querySelectorAll(".ta-immersive__field").forEach((f) =>
          f.getAnimations?.().forEach((a) => a.updatePlaybackRate(drift)));
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => {
      off();
      cancelAnimationFrame(raf);
      el.style.removeProperty("--ta-glow-opacity");
      el.style.removeProperty("--ta-glow-scale");
      el.querySelectorAll(".ta-immersive__field").forEach((f) =>
        f.getAnimations?.().forEach((a) => a.updatePlaybackRate(1)));
    };
  }, [target, source, glow, reduced, fps]);
}
```

  If `useReducedMotion` imported from `./Visualizer` creates an import cycle that lint objects
  to, move `useReducedMotion` into `src/motion.ts` and import it from there in both files.

- [ ] **Step 4: CSS.** In `.ta-artwork__glow` (`src/styles/components.css`), replace `opacity: 0.55;` with:

```css
  opacity: var(--ta-glow-opacity, 0.55);
  transform: scale(var(--ta-glow-scale, 1));
  transform-origin: 50% 45%;
```

  The glow only sits beneath the cover, never behind text, so the contrast check is unaffected.

- [ ] **Step 5: The setting.** In `MaterialSettings.tsx`, read `glow` from `useMaterials()` and add the following after the motion-tilt checkbox block:

```tsx
      <SelectField
        label="Glow behind the cover"
        hint="In Now playing, the light behind the cover moves with the music."
        options={[
          { value: "off", label: "Off" },
          { value: "subtle", label: "Subtle" },
          { value: "lively", label: "Lively" },
        ]}
        value={glow}
        onChange={(e) => updateMaterials({ glow: e.target.value as GlowLevel })}
      />
```

  Import `type GlowLevel` from `../materials`. If `SelectField` has no `hint` prop, drop it.
  Add a test to `materials.test.tsx` that renders `MaterialSettings`, picks "Lively", and expects
  `localStorage["tonearm.materials"]` to contain `"glow":"lively"`.

- [ ] **Step 6: Export** `useReactiveGlow`, `shapeGlow` and `restingGlow` from `src/index.ts`.

- [ ] **Step 7: Run the tests**

Run `pnpm --filter @tonearm/design test && pnpm --filter @tonearm/design typecheck && pnpm lint && pnpm tokens:check`.
Expected: pass.

- [ ] **Step 8: Commit**

```bash
git add ui/packages/design/src
git commit -m "feat(design): cover glow that moves with the music

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 10: Now Playing and the gallery

**Files:**
- Modify: `ui/packages/design/src/components/NowPlayingView.tsx`, `src/styles/components.css`, `ui/packages/design/gallery/main.tsx`, `src/components/views.test.tsx`

**Interfaces:**
- Consumes: `Visualizer` (Task 8), `useReactiveGlow` (Task 9), `simulatedVisualizer` (Task 6).
- Produces: in `Shared` props, `visualizer?: VisualizerSource | null`. `undefined` means the feature is absent (no tab or button); `null` means unavailable (casting). `NowPlayingTab` gains `"visualizer"`.

- [ ] **Step 1: Write the failing tests** (append to `views.test.tsx`; reuse the demo props
  the file already passes to `MobileNowPlaying`, following the closest existing test):

```tsx
describe("Now Playing visualizer", () => {
  it("adds a Visualizer tab on desktop when a source is given", async () => {
    const user = userEvent.setup();
    function Host() {
      const [tab, setTab] = useState<NowPlayingTab>("queue");
      return <NowPlayingView {...desktopProps} visualizer={null} tab={tab} onTabChange={setTab} />;
    }
    render(<Host />);
    await user.click(screen.getByRole("tab", { name: "Visualizer" }));
    expect(screen.getByText("Not available while casting")).toBeTruthy();
  });

  it("has no Visualizer tab without a source", () => {
    render(<NowPlayingView {...desktopProps} tab="queue" onTabChange={() => {}} />);
    expect(screen.queryByRole("tab", { name: "Visualizer" })).toBeNull();
  });

  it("swaps the cover for the visualizer on phones, like lyrics", async () => {
    const user = userEvent.setup();
    render(<MobileNowPlaying {...mobileProps} visualizer={null} />);
    const button = screen.getByRole("button", { name: "Visualizer" });
    await user.click(button);
    expect(button.getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByText("Not available while casting")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Lyrics" }));
    expect(button.getAttribute("aria-pressed")).toBe("false");
  });
});
```

  Define `desktopProps` and `mobileProps` at the top of the block from the `../demo` exports the
  file already imports (`demoBitPerfectPath`, `demoDetails`, `demoLyrics`, `demoQueue`), plus a
  `track` object shaped like the existing `MobileNowPlaying` test in this file. Import
  `NowPlayingView` and `type NowPlayingTab` from `./NowPlayingView`.

- [ ] **Step 2: Run them and see them fail**

Run `pnpm --filter @tonearm/design test -- views`. Expected: fail, because there's no Visualizer tab or button.

- [ ] **Step 3: Desktop.** In `NowPlayingView.tsx`:
  - `export type NowPlayingTab = "lyrics" | "queue" | "details" | "signal" | "visualizer";`
  - Add `/** Visualizer frames; null while casting, absent where there is no engine. */ visualizer?: VisualizerSource | null | undefined;` to `Shared`.
  - In `NowPlayingView`, call `useReactiveGlow(view, props.visualizer);`.
  - Build the tabs array, then append the Visualizer tab only when `props.visualizer !== undefined`:

```tsx
              ...(props.visualizer !== undefined
                ? [{
                    id: "visualizer" as const,
                    label: "Visualizer",
                    content: <Visualizer source={props.visualizer} pickers="inline" active={tab === "visualizer"} />,
                  }]
                : []),
```

  - If the app restores a saved `"visualizer"` tab where there is no source, `Tabs` finds no
    current tab. Guard it: `value={props.visualizer === undefined && tab === "visualizer" ? "queue" : tab}`.

- [ ] **Step 4: Phones.** In `MobilePlayerContent`:
  - Replace `const [showLyrics, setShowLyrics] = useState(false);` with:

```tsx
  const [face, setFace] = useState<"cover" | "lyrics" | "visualizer">("cover");
  const showLyrics = face === "lyrics";
  const showVisualizer = face === "visualizer";
  const toggle = (f: "lyrics" | "visualizer") => setFace((v) => (v === f ? "cover" : f));
```

  - Change every `setShowLyrics((v) => !v)` to `toggle("lyrics")`. Change `data-cover={!showLyrics || undefined}`
    and the cover's `inert`/`aria-hidden` to use `face === "cover"`. Change `motionTilt && !showLyrics` to
    `motionTilt && face === "cover"`. Change `transitionName={s.slot === 0 && !showLyrics ...}` to `face === "cover"`.
  - The swipe handlers apply only on the cover face: `{...(face === "cover" ? cover : {})}`.
  - After the lyrics `Glass`, add:

```tsx
        {props.visualizer !== undefined && (
          <Glass level="thin" className="ta-np-mobile__visualizer" inert={!showVisualizer} aria-hidden={!showVisualizer}>
            <Visualizer source={props.visualizer} pickers="menu" fps={30} active={showVisualizer} />
          </Glass>
        )}
```

  - In `ta-np-mobile__actions`, after the Lyrics button:

```tsx
          {props.visualizer !== undefined && (
            <IconButton label="Visualizer" icon={<AudioLines size={20} />} pressed={showVisualizer} onClick={() => toggle("visualizer")} />
          )}
```

    Import `AudioLines` from `lucide-react`.
  - Glow: in `MobileNowPlaying`, call `useReactiveGlow(section, props.visualizer, 30);`. In the slot
    `Artwork`, add `glow={s.slot === 0 && glowLevel !== "off"}`, where
    `const { glow: glowLevel } = useMaterials();` (already imported). Phones only show the cover
    glow when the setting is on.
  - In the CSS, give `.ta-np-mobile__visualizer` the same rules as `.ta-np-mobile__lyrics`: add it to
    each selector list that names `.ta-np-mobile__lyrics` (lines around 1990–2110), with the `data-cover` rules
    becoming `:not([data-face="visualizer"])`. To keep it simple, set
    `data-face={face}` on `.ta-np-mobile__main` next to `data-cover`, and add:

```css
.ta-np-mobile__main:not([data-face="visualizer"]) .ta-np-mobile__visualizer {
  opacity: 0; visibility: hidden; pointer-events: none;
  transform: translateY(var(--ta-space-8)) scale(0.96);
  transition-delay: 0s, 0s, var(--ta-motion-duration-slow);
}
.ta-np-mobile__main[data-face="lyrics"] .ta-np-mobile__lyrics { opacity: 1; visibility: visible; pointer-events: auto; transform: none; }
```

    Add `.ta-np-mobile__visualizer` to the base rule with `.ta-np-mobile__lyrics` (position, inset and
    transition), and make sure the lyrics face hides on the visualizer face: the existing
    `:not([data-cover])` rules show lyrics on any non-cover face. Change the lyrics-visible
    conditions to `[data-face="lyrics"]` and keep `data-cover` for the cover rules. Check it in the
    gallery (Step 6).

- [ ] **Step 5: Gallery.** In `gallery/main.tsx`, pass `visualizer={simulatedVisualizer}` to both
  `NowPlayingView` and `MobileNowPlaying`. Import `simulatedVisualizer` from `../src`, or the path
  the gallery uses for other design imports.

- [ ] **Step 6: Run the tests and check the gallery**

Run `pnpm --filter @tonearm/design test && pnpm --filter @tonearm/design typecheck && pnpm lint && pnpm --filter @tonearm/design build`.
Expected: pass.

Then run `pnpm --filter @tonearm/design dev`, open the printed URL, and check:
- desktop: the Visualizer tab, all seven styles, and the pickers;
- mobile: the Visualizer button, the menu, swiping, and Lyrics and Visualizer switching off each other;
- with Glow set to Subtle and then Lively (Advanced materials, if shown in the gallery, or via `localStorage`), the glow behind the cover moves.

Stop the dev server afterwards.

- [ ] **Step 7: Commit**

```bash
git add ui/packages/design
git commit -m "feat(design): Visualizer in Now Playing on desktop and phones

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 11: App wiring, docs and checklist

**Files:**
- Modify: `apps/tonearm-app/src/bridge.ts`, `apps/tonearm-app/src/TonearmApp.tsx`, `apps/tonearm-app/src/bridge.test.ts`, `docs/testing/manual-checklist.md` (patch method, below), `docs/PLAN.md`

**Interfaces:**
- Consumes: `createVisualizerHub` and `VisualizerFrame` (Task 6), and the Rust commands (Task 5).
- Produces, in `bridge.ts`:
  - `export function createEngineVisualizer(call: typeof invoke, ChannelType: typeof Channel): VisualizerSource`
  - `export const engineVisualizer: VisualizerSource | undefined`, which is `undefined` outside Tauri

- [ ] **Step 1: Write the failing test** (`bridge.test.ts`):

```ts
import { createEngineVisualizer } from "./bridge";

it("streams visualizer frames over a channel and stops the same subscription", async () => {
  const calls: [string, Record<string, unknown>][] = [];
  const call = (async (cmd: string, args: Record<string, unknown>) => {
    calls.push([cmd, args]);
    return cmd === "visualizer_subscribe" ? 7 : undefined;
  }) as never;
  class FakeChannel { onmessage: (m: unknown) => void = () => {}; }
  const source = createEngineVisualizer(call, FakeChannel as never);
  const frames: unknown[] = [];
  const off = source.subscribe(["spectrum"], 60, (f) => frames.push(f));
  const channel = calls[0]![1].channel as FakeChannel;
  channel.onmessage({ available: true, spectrum: [] });
  expect(frames).toHaveLength(1);
  off();
  await new Promise((r) => setTimeout(r, 0));
  expect(calls[0]![0]).toBe("visualizer_subscribe");
  expect(calls[0]![1]).toMatchObject({ kinds: ["spectrum"], fps: 60 });
  expect(calls[1]).toEqual(["visualizer_stop", { id: 7 }]);
});
```

- [ ] **Step 2: Run it and see it fail**

Run `pnpm --filter @tonearm/app test -- bridge`. Expected: fail, because `createEngineVisualizer` doesn't exist.

- [ ] **Step 3: Implement** in `bridge.ts` (change the existing `@tauri-apps/api/core` import to include `Channel`):

```ts
import { Channel, convertFileSrc, invoke } from "@tauri-apps/api/core";
import { createVisualizerHub, type VisualizerFrame, type VisualizerSource } from "@tonearm/design";

/** Visualizer frames from the engine's output, shared by every visible consumer. */
export function createEngineVisualizer(call: typeof invoke, ChannelType: typeof Channel): VisualizerSource {
  return createVisualizerHub((kinds, fps, onFrame) => {
    const channel = new ChannelType<VisualizerFrame>();
    channel.onmessage = onFrame;
    const id = call<number>("visualizer_subscribe", { kinds, fps, channel });
    return () => void id.then((i) => call("visualizer_stop", { id: i })).catch(() => {});
  });
}

export const engineVisualizer: VisualizerSource | undefined = inTauri()
  ? createEngineVisualizer(invoke, Channel)
  : undefined;
```

  `inTauri` is defined in `bridge.ts`. If it's declared below this point as a `const`, move
  `engineVisualizer` below it.

- [ ] **Step 4: Pass it to Now Playing** in `TonearmApp.tsx`:
  - `const casting = route.target !== null;`. Check `useCastPlayer` for the exact meaning: `route.target` is set while a receiver plays.
  - `const visualizer = engineVisualizer && (casting ? null : engineVisualizer);`
  - Pass `visualizer={visualizer}` to both `NowPlayingView` (around line 1203) and `MobileNowPlaying` (around line 1013).
  - The phone's 30 fps is set inside `MobileNowPlaying` (Task 10). Desktop uses 60.

- [ ] **Step 5: Docs**
  - In `docs/PLAN.md` "Phase 5 — Extras", add a line: "Visualizer (spectrum, meters, scope) and a cover glow that moves with the music."
  - Add to `docs/testing/manual-checklist.md` without touching the user's uncommitted hunks:

```bash
F=docs/testing/manual-checklist.md
S=/tmp/claude-1000/s/105480008897/scratchpad   # or any temp dir
git show HEAD:$F > $S/head.md && cp $S/head.md $S/new.md
# Edit $S/new.md: add a "Visualizer" section with the items below.
diff -u --label a/$F --label b/$F $S/head.md $S/new.md > $S/vis.patch
git apply --cached $S/vis.patch
# Apply the same edit to the working file $F.
```

  Checklist items:
  - Desktop (PipeWire and ALSA `hw:` with a USB DAC): the spectrum, meters and scope move in time with what you hear. Pausing makes them fall to rest, seeking doesn't flash old audio, and a 1 kHz test tone peaks at 1 kHz.
  - Android (system output and USB DAC): the visualizer is smooth at 30 fps, and battery use while it's open for 10 minutes is acceptable.
  - Clip lights on a clipping test file and stays off on a normal master. True peak reads above sample peak on a loud modern master.
  - Casting: the tab or face says "Not available while casting", and the glow stays still.
  - Glow behind the cover: Subtle and Lively in both themes, desktop and phone. Off is unchanged from before.
  - Bit-perfect: the Signal Path stays Bit-perfect with the visualizer open.

- [ ] **Step 6: Run all checks**

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm lint && pnpm typecheck && pnpm test && pnpm build
pnpm tokens:check
```

  Also build the Android Rust target: `cargo check -p tonearm-app --target aarch64-linux-android`
  (if the target is installed), or the Gradle `--offline` `:app:compileArm64DebugKotlin` task
  used before.

  Expected: everything passes.

- [ ] **Step 7: Commit**

```bash
git add apps/tonearm-app/src docs/PLAN.md
git commit -m "feat(app): show the visualizer and the reactive glow in Now Playing

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

  The checklist hunk is already staged with `--cached`; check `git diff --cached --stat` lists it
  before committing.
