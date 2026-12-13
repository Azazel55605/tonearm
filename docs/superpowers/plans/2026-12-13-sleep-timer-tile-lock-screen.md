# Sleep Timer, Quick Settings Tile and Lock-Screen Controls Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A sleep timer (minutes, end of track, end of album) on this device and on receivers, an
Android Quick Settings tile, and the Signal Path line plus favourite and shuffle buttons in the
Android media notification and lock screen.

**Architecture:** The engine learns to stop at a track or album boundary and to fade out and
pause. The app's native code owns the timer, so it keeps running when Android slows the web view
down, and it pauses receivers through the existing receiver loop. The web view shows a moon
button and menu, and reports favourite track IDs to native code so the lock-screen heart works
while the web view sleeps. Android gets a `TileService` and media-session custom actions.

**Tech Stack:** Rust (tonearm-engine, Tauri 2 app), TypeScript/React (design system and app),
Kotlin (Android platform media session, `TileService`).

**Spec:** `docs/superpowers/specs/2026-12-13-sleep-timer-tile-lock-screen-design.md`

## Global Constraints

- Sleep timer choices: 15, 30, 45 or 60 minutes, End of track, End of album, Cancel timer.
- The minutes fade is 10 s, equal-power (cos), then pause. DSD that can't be scaled pauses at once.
- During the fade the Processing stage reads "Sleep fade" and is *Modified*; before and after the
  path is unchanged.
- While a stop point is set, the crossfade into the next track is skipped.
- Pausing by hand keeps a timer. The queue ending ends it.
- Switching between this device and a receiver keeps the timer.
- Receivers: minutes pause without a fade; end of track or album pauses when the receiver moves
  on and seeks it to 0.
- Lock-screen buttons: favourite (heart) and shuffle. Shuffle is hidden while playing on a receiver.
- Notification sub-text: the widget's Signal Path text, e.g. "Bit-perfect · 96 kHz / 24-bit".
- Tile: tap plays or pauses; with nothing loaded it opens the app; long-press opens the app.
- Android 13+: Settings → Playback → **Add to Quick Settings**.
- UI rules from `CLAUDE.md`: tokens only, `ta-` classes in cascade layers, icon-only buttons have a
  `label`, sentence-case copy with verbs that say what happens.
- Rust: `cargo clippy --workspace --all-targets -- -D warnings` (pedantic) must pass.
- The `android` Rust module and Kotlin compile only with the Android NDK and SDK. Where a step
  says "Android build", run `pnpm --filter @tonearm/app tauri android build --debug --target aarch64 --apk`
  and `./gradlew :app:testDebugUnitTest` in `apps/tonearm-app/src-tauri/gen/android` on a machine
  with both. Keep Android logic in host-testable modules wherever possible.
- Never claim device behaviour works without a device test; add checks to
  `docs/testing/manual-checklist.md`. That file and `docs/testing/bugs-improvements.md` may hold
  uncommitted edits by the user: commit only your own lines (see Task 10).
- Every commit ends with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

---

## File structure

| File | Responsibility |
| --- | --- |
| `crates/tonearm-engine/src/player.rs` | `StopPoint`, `StopReason`, `Command::StopAfter`, `Command::SleepFade`, `Event::Stopped`; stop at boundaries; start, finish and cancel the fade. |
| `crates/tonearm-engine/src/sound/chain.rs` | The sleep fade's gain ramp after the filters, before quantization; "Sleep fade" in `describe`. |
| `crates/tonearm-engine/src/lib.rs` | Export `StopPoint`, `StopReason`. |
| `apps/tonearm-app/src-tauri/src/sleep.rs` (new) | Timer state, parsing, expiry thread, commands `sleep_get`/`sleep_set`, ending the timer on engine events and receiver track changes. |
| `apps/tonearm-app/src-tauri/src/favourites.rs` (new) | Favourite track IDs reported by the web view, the heart for a track, `media_favourites`, `toggle`. |
| `apps/tonearm-app/src-tauri/src/playback.rs` | `PlayerEvent::Stopped`. |
| `apps/tonearm-app/src-tauri/src/casting_system.rs` | `pause_receiver` with one retry; sleep hook in the receiver loop. |
| `apps/tonearm-app/src-tauri/src/lib.rs` | `AppState.sleep`, `AppState.favourites`, module declarations, event hook, commands. |
| `apps/tonearm-app/src-tauri/src/android/media.rs`, `android.rs` | Heart and shuffle events to Kotlin, `favourite`/`shuffle` controls, tile JNI calls. |
| `ui/packages/design/src/components/SleepTimer.tsx` (new) | Moon button, remaining-time text, menu. |
| `ui/packages/design/src/components/NowPlayingView.tsx` | `sleepTimer` slot on desktop and phone. |
| `apps/tonearm-app/src/sleep.ts` (new) | `useSleepTimer` hook. |
| `apps/tonearm-app/src/bridge.ts` | `sleep`, `media`, `outputs.tile`/`addTile` wrappers. |
| `apps/tonearm-app/src/listening.ts` | `reportFavourites`. |
| `apps/tonearm-app/src/TonearmApp.tsx`, `SoundSettings.tsx` | Wiring, favourites sync, Add to Quick Settings. |
| `…/gen/android/app/src/main/java/…/MediaExtras.kt` (new) | `Heart`, `ExtraAction`, `extraActions`, `TileView` (pure, unit-tested). |
| `…/PlaybackService.kt` | Custom actions, notification actions and sub-text, tile refresh. |
| `…/TonearmTile.kt` (new) | The `TileService`. |
| `…/AudioBridge.kt`, `AndroidManifest.xml`, `res/drawable/ic_media_*.xml` | Tile state and add request, service declaration, icons. |

---

### Task 1: Engine stops at a track or album boundary

**Files:**
- Modify: `crates/tonearm-engine/src/player.rs`
- Modify: `crates/tonearm-engine/src/lib.rs:27`

**Interfaces:**
- Produces: `pub enum StopPoint { Track, Album }`, `pub enum StopReason { StopPoint, SleepFade }`,
  `Command::StopAfter(Option<StopPoint>)`, `Event::Stopped(StopReason)`, all exported from the
  crate root. (`StopReason::SleepFade` is emitted from Task 2.)

- [ ] **Step 1: Write the failing tests**

Append to `crates/tonearm-engine/src/player.rs`:

```rust
#[cfg(test)]
mod stop_tests {
    use super::*;
    use crate::MemoryOutput;
    use crate::testing::write_wav;

    fn track(dir: &std::path::Path, id: &str, album: &str, value: i32, frames: usize) -> TrackSpec {
        let path = dir.join(format!("{id}.wav"));
        write_wav(&path, 48_000, 16, 1, &vec![value; frames]);
        TrackSpec {
            album_id: Some(album.into()),
            ..TrackSpec::file(id, &path)
        }
    }

    fn engine(out: &MemoryOutput) -> (Engine, Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        (Engine::new(Box::new(out.clone()), tx, Arc::default()), rx)
    }

    fn play_until_still(engine: &mut Engine) {
        while engine.state == PlaybackState::Playing {
            engine.pump();
        }
    }

    #[test]
    fn stops_at_the_end_of_the_track_and_waits_at_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, rx) = engine(&out);
        engine.handle(Command::Load {
            queue: vec![
                track(dir.path(), "a", "x", 1000, 4_800),
                track(dir.path(), "b", "x", 2000, 4_800),
            ],
            start: 0,
            play: true,
        });
        engine.handle(Command::StopAfter(Some(StopPoint::Track)));
        play_until_still(&mut engine);
        assert_eq!(engine.state, PlaybackState::Paused);
        assert_eq!(engine.index, 1);
        assert!(out.log().int.iter().all(|&s| s == 1000));
        assert!(rx.try_iter().any(|e| e == Event::Stopped(StopReason::StopPoint)));
        // Play continues from the start of the next track; the stop point is used up.
        engine.handle(Command::Play);
        play_until_still(&mut engine);
        assert_eq!(engine.state, PlaybackState::Stopped);
        assert_eq!(out.log().int.iter().filter(|&&s| s == 2000).count(), 4_800);
    }

    #[test]
    fn stops_where_the_album_changes() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, _rx) = engine(&out);
        engine.handle(Command::Load {
            queue: vec![
                track(dir.path(), "a", "x", 1000, 4_800),
                track(dir.path(), "b", "x", 2000, 4_800),
                track(dir.path(), "c", "y", 3000, 4_800),
            ],
            start: 0,
            play: true,
        });
        engine.handle(Command::StopAfter(Some(StopPoint::Album)));
        play_until_still(&mut engine);
        assert_eq!(engine.state, PlaybackState::Paused);
        assert_eq!(engine.index, 2);
        assert_eq!(out.log().int.len(), 9_600);
        assert!(!out.log().int.contains(&3000));
    }

    #[test]
    fn a_stop_point_skips_the_crossfade() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, _rx) = engine(&out);
        engine.handle(Command::SetCrossfade(Some(1)));
        engine.handle(Command::Load {
            queue: vec![
                track(dir.path(), "a", "x", 1000, 144_000),
                track(dir.path(), "b", "y", 2000, 144_000),
            ],
            start: 0,
            play: true,
        });
        // Without the stop point this queue would crossfade: make the next track ready.
        let prepared = engine.prepared.as_mut().unwrap();
        prepared.ready = Some(prepared.receiver.recv().unwrap());
        engine.handle(Command::StopAfter(Some(StopPoint::Track)));
        play_until_still(&mut engine);
        assert_eq!(engine.state, PlaybackState::Paused);
        assert_eq!(engine.index, 1);
        assert!(out.log().int.iter().all(|&s| s == 1000));
    }

    #[test]
    fn the_last_track_ends_the_queue_and_the_stop_point() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, rx) = engine(&out);
        engine.handle(Command::Load {
            queue: vec![track(dir.path(), "a", "x", 1000, 4_800)],
            start: 0,
            play: true,
        });
        engine.handle(Command::StopAfter(Some(StopPoint::Track)));
        play_until_still(&mut engine);
        assert_eq!(engine.state, PlaybackState::Stopped);
        assert_eq!(engine.stop_after, None);
        assert!(rx.try_iter().any(|e| e == Event::QueueEnded));
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p tonearm-engine stop_tests`
Expected: compile errors: `StopPoint`, `StopReason`, `Command::StopAfter`, `Event::Stopped` and
`stop_after` don't exist.

- [ ] **Step 3: Add the types, command, event and field**

In `player.rs`, after the `Repeat` enum:

```rust
/// Where a sleep timer stops playback in the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopPoint {
    /// When the current track ends.
    Track,
    /// When the last queued track of the current album ends.
    Album,
}

/// Why the player paused by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// A stop point was reached; the next track waits at its start.
    StopPoint,
    /// A sleep fade finished.
    SleepFade,
}
```

In `enum Command`, after `SetRepeat(Repeat),`:

```rust
    /// Stop at the next track or album boundary, or `None` to play on. Kept until it is reached
    /// or the queue ends.
    StopAfter(Option<StopPoint>),
```

In `enum Event`, after `QueueEnded,`:

```rust
    /// The player paused by itself, for a sleep timer.
    Stopped(StopReason),
```

In `struct Engine`, after `crossfade: Option<u32>,`:

```rust
    /// A sleep timer's stop point.
    stop_after: Option<StopPoint>,
```

and in `Engine::new`, after `crossfade: None,`: `stop_after: None,`.

In `lib.rs` change the player export to:

```rust
pub use player::{
    Command, Event, PlaybackState, Player, Repeat, StopPoint, StopReason, TrackSource, TrackSpec,
};
```

- [ ] **Step 4: Handle the command and stop at the boundary**

In `Engine::handle`, add an arm next to `Command::SetCrossfade`:

```rust
            Command::StopAfter(point) => self.stop_after = point,
```

Add this method to `impl Engine` (next to `next_index`):

```rust
    /// Whether the stop point ends playback before the track at `next`.
    fn stop_applies(&self, next: usize) -> bool {
        match self.stop_after {
            None => false,
            Some(StopPoint::Track) => true,
            Some(StopPoint::Album) => {
                let album = |i: usize| self.queue.get(i).and_then(|t| t.album_id.as_deref());
                next == self.index || album(self.index).is_none() || album(self.index) != album(next)
            }
        }
    }
```

In `next_fade`, right after `let next = self.next_index()?;` add:

```rust
        if self.stop_applies(next) {
            return None;
        }
```

Replace `advance` with:

```rust
    /// Moves to the next track without touching the output, so the join is
    /// gapless when the format stays the same. At a stop point the track before
    /// it plays out and the next one waits, paused, at its start.
    fn advance(&mut self) {
        self.fade = None;
        if let Some(next) = self.next_index() {
            if self.stop_applies(next) {
                self.stop_after = None;
                if let Some(k) = self.sink.as_mut() {
                    let _ = k.drain(&self.tap);
                }
                self.index = next;
                self.open_current();
                if self.current.is_some() {
                    self.set_state(PlaybackState::Paused);
                }
                self.emit(Event::Stopped(StopReason::StopPoint));
                return;
            }
            self.index = next;
            self.open_current();
        } else {
            self.current = None;
            self.finish_queue();
        }
    }
```

In `finish_queue`, add `self.stop_after = None;` as its first line.

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p tonearm-engine stop_tests`
Expected: 4 passed.

- [ ] **Step 6: Pass the event on to the web view**

The app matches `Event` exhaustively. In `apps/tonearm-app/src-tauri/src/playback.rs`, add to
`enum PlayerEvent` after `QueueEnded,`:

```rust
    /// The player paused by itself for the sleep timer: `stopPoint` or `sleepFade`.
    Stopped {
        reason: &'static str,
    },
```

and to `impl From<Event> for PlayerEvent`:

```rust
            Event::Stopped(reason) => Self::Stopped {
                reason: match reason {
                    tonearm_engine::StopReason::StopPoint => "stopPoint",
                    tonearm_engine::StopReason::SleepFade => "sleepFade",
                },
            },
```

Add a test to the existing `tests` module in `playback.rs`:

```rust
    #[test]
    fn sleep_stops_serialise_with_a_reason() {
        let json = serde_json::to_value(PlayerEvent::from(Event::Stopped(
            tonearm_engine::StopReason::StopPoint,
        )))
        .unwrap();
        assert_eq!(json, serde_json::json!({"type": "stopped", "reason": "stopPoint"}));
    }
```

In `apps/tonearm-app/src-tauri/src/android/media.rs`, add `| PlayerEvent::Stopped { .. }` to the
arm that returns `None` (`PlayerEvent::OutputBuffer { .. } | PlayerEvent::Output { .. } |
PlayerEvent::Modes { .. } => None`).

In `apps/tonearm-app/src/bridge.ts`, add to the `PlayerEvent` union:

```ts
  | { type: "stopped"; reason: "stopPoint" | "sleepFade" }
```

Run: `cargo clippy --workspace --all-targets -- -D warnings && cargo test -p tonearm-engine && cargo test -p tonearm-app playback:: && pnpm typecheck`
Expected: no warnings; all pass.

- [ ] **Step 7: Commit**

```bash
git add crates/tonearm-engine apps/tonearm-app/src-tauri/src apps/tonearm-app/src/bridge.ts
git commit -m "feat(engine): stop at the end of a track or album for a sleep timer

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: Engine sleep fade

**Files:**
- Modify: `crates/tonearm-engine/src/sound/chain.rs`
- Modify: `crates/tonearm-engine/src/player.rs`

**Interfaces:**
- Consumes: `StopReason::SleepFade`, `Event::Stopped` (Task 1).
- Produces: `Command::SleepFade`; `Chain::start_sleep_fade(frames: u64) -> bool`,
  `Chain::sleeping() -> bool`, `Chain::sleep_faded() -> bool`, `Chain::stop_sleep_fade()`.

- [ ] **Step 1: Write the failing chain tests**

Append to `crates/tonearm-engine/src/sound/chain.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn pcm(rate: u32) -> AudioFormat {
        AudioFormat {
            sample_rate: rate,
            bit_depth: 24,
            channels: 1,
            encoding: SampleEncoding::PcmFloat,
        }
    }

    #[test]
    fn a_sleep_fade_follows_an_equal_power_curve_to_silence() {
        let mut chain = Chain::new(pcm(1000));
        assert!(chain.start_sleep_fade(1000));
        assert!(chain.active());
        let mut buf = vec![1.0; 1200];
        chain.process(&mut buf);
        assert!((buf[0] - 1.0).abs() < 1e-9);
        assert!((buf[500] - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-3);
        assert!(buf[1000..].iter().all(|&v| v == 0.0));
        assert!(chain.sleep_faded());
        assert_eq!(chain.describe(false)[0], "Sleep fade");
        chain.stop_sleep_fade();
        assert!(!chain.active() && !chain.sleeping());
    }

    #[test]
    fn dsd_cannot_fade() {
        let mut chain = Chain::new(AudioFormat {
            sample_rate: 2_822_400,
            bit_depth: 1,
            channels: 2,
            encoding: SampleEncoding::Dsd,
        });
        assert!(!chain.start_sleep_fade(1000));
        assert!(!chain.sleeping());
    }

    #[test]
    fn a_reset_cancels_the_fade() {
        let mut chain = Chain::new(pcm(1000));
        chain.start_sleep_fade(1000);
        chain.reset();
        assert!(!chain.sleeping());
    }
}
```

`Chain::process` applies the filters and the fade to `buf` in place, then quantizes, so the test
reads `buf`.

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p tonearm-engine chain::tests`
Expected: compile errors: `start_sleep_fade` and friends don't exist.

- [ ] **Step 3: Implement the fade in the chain**

In `chain.rs`, add after the `Filters` impl:

```rust
/// A sleep timer's fade: equal-power from full level to silence over `total` frames.
#[derive(Debug, Clone, Copy)]
struct SleepFade {
    total: u64,
    done: u64,
}

impl SleepFade {
    fn gain(self) -> f64 {
        if self.done >= self.total {
            0.0
        } else {
            #[allow(clippy::cast_precision_loss)]
            let x = self.done as f64 / self.total as f64;
            (std::f64::consts::FRAC_PI_2 * x).cos()
        }
    }
}
```

Add a field `sleep: Option<SleepFade>,` to `struct Chain` and `sleep: None,` in `Chain::new`.

Add methods to `impl Chain`:

```rust
    /// Starts fading to silence over `frames`. False for DSD, which can't be scaled.
    pub fn start_sleep_fade(&mut self, frames: u64) -> bool {
        if !matches!(
            self.format.encoding,
            SampleEncoding::PcmInt | SampleEncoding::PcmFloat
        ) {
            return false;
        }
        self.sleep = Some(SleepFade {
            total: frames.max(1),
            done: 0,
        });
        self.report_changed = true;
        true
    }

    #[must_use]
    pub fn sleeping(&self) -> bool {
        self.sleep.is_some()
    }

    /// The fade reached silence.
    #[must_use]
    pub fn sleep_faded(&self) -> bool {
        self.sleep.is_some_and(|f| f.done >= f.total)
    }

    /// Back to full level.
    pub fn stop_sleep_fade(&mut self) {
        if self.sleep.take().is_some() {
            self.report_changed = true;
        }
    }
```

Change `active` to `self.filters.active() || self.previous.is_some() || self.sleep.is_some()`.

Change `processed_prefix` to:

```rust
    pub fn processed_prefix(&self, len: usize) -> usize {
        if self.filters.active() || self.sleep.is_some() {
            len
        } else {
            len.min(self.ramp_samples())
        }
    }
```

In `process`, just before `self.quantizer.quantize(buf)`, add:

```rust
        if let Some(fade) = &mut self.sleep {
            for frame in buf.chunks_exact_mut(usize::from(self.format.channels)) {
                let gain = fade.gain();
                for v in frame {
                    *v *= gain;
                }
                fade.done = (fade.done + 1).min(fade.total);
            }
        }
```

In `reset`, add `self.sleep = None;`.

In `describe`, after the `if fading { … }` block add:

```rust
        if self.sleep.is_some() {
            parts.insert(0, "Sleep fade".into());
        }
```

- [ ] **Step 4: Run the chain tests**

Run: `cargo test -p tonearm-engine chain::tests`
Expected: 3 passed.

- [ ] **Step 5: Write the failing engine tests**

Append inside `mod stop_tests` in `player.rs`:

```rust
    fn fading_engine(out: &MemoryOutput, dir: &std::path::Path) -> (Engine, Receiver<Event>) {
        let path = dir.join("long.wav");
        write_wav(&path, 8_000, 16, 1, &vec![8000; 8_000 * 13]);
        let (mut engine, rx) = engine(out);
        engine.handle(Command::Load {
            queue: vec![TrackSpec::file("t", &path)],
            start: 0,
            play: true,
        });
        engine.pump();
        (engine, rx)
    }

    #[test]
    fn a_sleep_fade_lowers_to_silence_then_pauses_and_resumes_bit_perfect() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, rx) = fading_engine(&out, dir.path());
        let before = out.log().int.len();
        engine.handle(Command::SleepFade);
        play_until_still(&mut engine);
        assert_eq!(engine.state, PlaybackState::Paused);
        let events: Vec<_> = rx.try_iter().collect();
        assert!(events.contains(&Event::Stopped(StopReason::SleepFade)));
        let paths: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                Event::SignalPath(p) => Some(p),
                _ => None,
            })
            .collect();
        assert!(paths.iter().any(|p| p.stages.iter().any(|s| s.summary.contains("Sleep fade"))));
        assert!(paths.last().unwrap().stages.iter().all(|s| !s.summary.contains("Sleep fade")));
        let log = out.log().int;
        let faded = &log[before..];
        assert!(faded.len() >= 80_000);
        assert!((faded[0] - 8000).abs() <= 2);
        assert!(faded[40_000] > 4000 && faded[40_000] < 6000);
        assert!(faded[79_999].abs() <= 2);
        assert!(faded.windows(2).all(|w| w[1] <= w[0] + 2));
        // Play resumes at full level, untouched.
        engine.handle(Command::Play);
        engine.pump();
        let resumed = &out.log().int[log.len()..];
        assert!(!resumed.is_empty() && resumed.iter().all(|&s| s == 8000));
    }

    #[test]
    fn transport_cancels_a_sleep_fade() {
        for command in [
            Command::Pause,
            Command::Seek(0),
            Command::Previous,
            Command::Jump(0),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let out = MemoryOutput::new();
            let (mut engine, _rx) = fading_engine(&out, dir.path());
            engine.handle(Command::SleepFade);
            engine.pump();
            assert!(engine.sink.as_ref().unwrap().chain.sleeping());
            engine.handle(command);
            assert!(!engine.sink.as_ref().unwrap().chain.sleeping());
        }
    }

    #[test]
    fn a_sleep_fade_while_paused_does_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, rx) = fading_engine(&out, dir.path());
        engine.handle(Command::Pause);
        engine.handle(Command::SleepFade);
        assert!(!engine.sink.as_ref().unwrap().chain.sleeping());
        assert!(!rx.try_iter().any(|e| matches!(e, Event::Stopped(_))));
    }
```

- [ ] **Step 6: Run them to verify they fail**

Run: `cargo test -p tonearm-engine stop_tests`
Expected: compile error: `Command::SleepFade` doesn't exist.

- [ ] **Step 7: Implement the engine side**

In `player.rs` add a constant next to `RESTART_AFTER_MS`:

```rust
/// How long a sleep timer's fade-out lasts.
const SLEEP_FADE_SECONDS: u64 = 10;
```

In `enum Command`, after `StopAfter(…)`:

```rust
    /// Fades out over 10 s, then pauses. Pause, Stop, Seek, Next, Previous, Jump or Load cancel
    /// the fade. Native DSD and DoP pause at once.
    SleepFade,
```

At the top of `Engine::handle`, before `match command`:

```rust
        if matches!(
            command,
            Command::Pause
                | Command::Stop
                | Command::Seek(_)
                | Command::Next
                | Command::Previous
                | Command::Jump(_)
                | Command::Load { .. }
        ) {
            self.cancel_sleep_fade();
        }
```

Add an arm in `handle`: `Command::SleepFade => self.sleep_fade(),`.

Add methods to `impl Engine`:

```rust
    fn sleep_fade(&mut self) {
        if self.state != PlaybackState::Playing {
            return;
        }
        let started = self.sink.as_mut().is_some_and(|k| {
            k.chain
                .start_sleep_fade(SLEEP_FADE_SECONDS * u64::from(k.accepted.sample_rate))
        });
        if started {
            self.report();
        } else {
            self.set_state(PlaybackState::Paused);
            self.emit(Event::Stopped(StopReason::SleepFade));
        }
    }

    fn cancel_sleep_fade(&mut self) {
        if let Some(k) = self.sink.as_mut().filter(|k| k.chain.sleeping()) {
            k.chain.stop_sleep_fade();
            self.report();
        }
    }
```

In `pump`, inside `Ok(Some(block))`, right after the `if let Err(e) = result { … return; }`
block, add:

```rust
                if self.sink.as_ref().is_some_and(|k| k.chain.sleep_faded()) {
                    if let Some(k) = self.sink.as_mut() {
                        k.chain.stop_sleep_fade();
                    }
                    self.report();
                    self.set_state(PlaybackState::Paused);
                    self.emit(Event::Stopped(StopReason::SleepFade));
                    return;
                }
```

- [ ] **Step 8: Run all engine tests and clippy**

Run: `cargo test -p tonearm-engine && cargo clippy -p tonearm-engine --all-targets -- -D warnings`
Expected: all pass, no warnings. The golden tests must still pass: nothing changes the path
unless a fade runs.

- [ ] **Step 9: Commit**

```bash
git add crates/tonearm-engine
git commit -m "feat(engine): fade out and pause for a sleep timer

The fade shows as a Modified Sleep fade stage only while it runs, and
transport commands cancel it.

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: App timer (`sleep.rs`)

**Files:**
- Create: `apps/tonearm-app/src-tauri/src/sleep.rs`
- Modify: `apps/tonearm-app/src-tauri/src/casting_system.rs`
- Modify: `apps/tonearm-app/src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `Command::StopAfter`, `Command::SleepFade`, `StopPoint`, `Event::Stopped` (Tasks 1–2).
- Produces: `sleep::{Mode, SleepState, Sleep, parse, receiver_stops, receiver_track,
  engine_event, sleep_get, sleep_set}`; `AppState.sleep: Arc<sleep::Sleep>`; Tauri events
  `sleep` (`{mode, endsAt}`) and `sleep-error` (string);
  `casting_system::System::pause_receiver(&self, app) -> bool` and the `control(command)` helper.
- Consumes: `PlayerEvent::Stopped` (Task 1).

- [ ] **Step 1: Write the failing tests**

Create `apps/tonearm-app/src-tauri/src/sleep.rs` with only the test module for now:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn parses_the_choices() {
        assert_eq!(parse("off", None, 0).unwrap(), SleepState::OFF);
        assert_eq!(
            parse("minutes", Some(30), 1_000).unwrap(),
            SleepState { mode: Mode::Minutes, ends_at: Some(1_801_000) }
        );
        assert_eq!(parse("track", None, 0).unwrap().mode, Mode::Track);
        assert_eq!(parse("album", None, 0).unwrap().mode, Mode::Album);
        assert!(parse("minutes", Some(20), 0).is_err());
        assert!(parse("minutes", None, 0).is_err());
        assert!(parse("later", None, 0).is_err());
    }

    #[test]
    fn serialises_for_the_web_view() {
        let json = serde_json::to_value(SleepState { mode: Mode::Minutes, ends_at: Some(5) }).unwrap();
        assert_eq!(json, serde_json::json!({"mode": "minutes", "endsAt": 5}));
    }

    #[test]
    fn receivers_stop_at_the_right_track() {
        assert!(receiver_stops(Mode::Track, Some(1), Some(1)));
        assert!(!receiver_stops(Mode::Album, Some(1), Some(1)));
        assert!(receiver_stops(Mode::Album, Some(1), Some(2)));
        assert!(receiver_stops(Mode::Album, None, Some(2)));
        assert!(!receiver_stops(Mode::Minutes, Some(1), Some(2)));
        assert!(!receiver_stops(Mode::Off, Some(1), Some(2)));
    }

    #[test]
    fn a_replaced_timer_never_fires() {
        let sleep = Arc::new(Sleep::default());
        let (tx, rx) = std::sync::mpsc::channel();
        let first = tx.clone();
        sleep.set(parse("minutes", Some(15), 0).unwrap(), Some(Duration::from_millis(40)), move || {
            first.send(15).unwrap();
        });
        sleep.set(parse("minutes", Some(30), 0).unwrap(), Some(Duration::from_millis(80)), move || {
            tx.send(30).unwrap();
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 30);
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        assert_eq!(sleep.get(), SleepState::OFF);
    }

    #[test]
    fn clearing_reports_whether_a_timer_was_set() {
        let sleep = Arc::new(Sleep::default());
        assert!(!sleep.clear());
        sleep.set(parse("track", None, 0).unwrap(), None, || {});
        assert!(sleep.clear());
        assert_eq!(sleep.get(), SleepState::OFF);
    }
}
```

Add `mod sleep;` to `lib.rs` after `mod server;`.

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p tonearm-app sleep::`
Expected: compile errors: `parse`, `SleepState`, `Mode`, `Sleep`, `receiver_stops` missing.

- [ ] **Step 3: Implement the timer**

Put this above the test module in `sleep.rs`:

```rust
//! The sleep timer: a number of minutes, or the end of the track or album. It runs here rather
//! than in the web view, which Android slows down while the screen is off.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{Emitter, Manager};
use tonearm_engine::{Command, StopPoint};

use crate::AppState;
use crate::playback::PlayerEvent;

/// The minute choices the menu offers.
pub const MINUTES: [u32; 4] = [15, 30, 45, 60];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Off,
    Minutes,
    Track,
    Album,
}

/// What the web view shows: the mode, and for minutes when they run out (Unix ms).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SleepState {
    pub mode: Mode,
    pub ends_at: Option<u64>,
}

impl SleepState {
    pub const OFF: Self = Self {
        mode: Mode::Off,
        ends_at: None,
    };

    /// The engine's stop point for this timer.
    #[must_use]
    pub fn stop_point(self) -> Option<StopPoint> {
        match self.mode {
            Mode::Track => Some(StopPoint::Track),
            Mode::Album => Some(StopPoint::Album),
            Mode::Off | Mode::Minutes => None,
        }
    }
}

impl Default for SleepState {
    fn default() -> Self {
        Self::OFF
    }
}

/// Reads a `sleep_set` request; `now_ms` is Unix time in milliseconds.
pub fn parse(mode: &str, minutes: Option<u32>, now_ms: u64) -> Result<SleepState, String> {
    let state = |mode| SleepState {
        mode,
        ends_at: None,
    };
    match mode {
        "off" => Ok(SleepState::OFF),
        "track" => Ok(state(Mode::Track)),
        "album" => Ok(state(Mode::Album)),
        "minutes" => match minutes {
            Some(m) if MINUTES.contains(&m) => Ok(SleepState {
                mode: Mode::Minutes,
                ends_at: Some(now_ms + u64::from(m) * 60_000),
            }),
            other => Err(format!(
                "A sleep timer runs for 15, 30, 45 or 60 minutes, not {other:?}."
            )),
        },
        other => Err(format!("unknown sleep timer mode {other:?}")),
    }
}

/// Whether a receiver moving between tracks of albums `from` and `to` ends this timer.
#[must_use]
pub fn receiver_stops(mode: Mode, from: Option<i64>, to: Option<i64>) -> bool {
    match mode {
        Mode::Track => true,
        Mode::Album => from.is_none() || from != to,
        Mode::Off | Mode::Minutes => false,
    }
}

#[derive(Default)]
struct Inner {
    state: SleepState,
    /// Changes with every new or ended timer, so an old expiry thread does nothing.
    generation: u64,
}

/// The current timer.
#[derive(Default)]
pub struct Sleep(Mutex<Inner>);

impl Sleep {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self) -> SleepState {
        self.lock().state
    }

    /// Replaces the timer. With `wait`, `fire` runs once that time has passed, unless the timer
    /// was replaced or ended first.
    pub fn set(
        self: &Arc<Self>,
        state: SleepState,
        wait: Option<Duration>,
        fire: impl FnOnce() + Send + 'static,
    ) {
        let generation = {
            let mut inner = self.lock();
            inner.state = state;
            inner.generation += 1;
            inner.generation
        };
        let Some(wait) = wait else { return };
        let me = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("tonearm-sleep".into())
            .spawn(move || {
                std::thread::sleep(wait);
                if me.end(Some(generation)) {
                    fire();
                }
            });
    }

    /// Ends the timer; with a generation, only if it is still that timer. True if one ended.
    fn end(&self, generation: Option<u64>) -> bool {
        let mut inner = self.lock();
        if inner.state.mode == Mode::Off || generation.is_some_and(|g| g != inner.generation) {
            return false;
        }
        inner.state = SleepState::OFF;
        inner.generation += 1;
        true
    }

    /// Ends whatever timer is set. True if one was.
    pub fn clear(&self) -> bool {
        self.end(None)
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn emit(app: &tauri::AppHandle, state: SleepState) {
    let _ = app.emit("sleep", state);
}

/// Ends the timer and the engine's stop point, and tells the web view.
fn end_timer(app: &tauri::AppHandle, s: &AppState) -> bool {
    if !s.sleep.clear() {
        return false;
    }
    s.playback().send(Command::StopAfter(None));
    emit(app, SleepState::OFF);
    true
}

#[tauri::command]
pub(super) fn sleep_get(s: tauri::State<'_, AppState>) -> SleepState {
    s.sleep.get()
}

#[tauri::command]
pub(super) fn sleep_set(
    app: tauri::AppHandle,
    mode: String,
    minutes: Option<u32>,
) -> Result<SleepState, String> {
    let state = parse(&mode, minutes, now_ms())?;
    let s = app.state::<AppState>();
    let wait = (state.mode == Mode::Minutes)
        .then(|| Duration::from_secs(u64::from(minutes.unwrap_or_default()) * 60));
    let handle = app.clone();
    s.sleep.set(state, wait, move || expire(&handle));
    s.playback().send(Command::StopAfter(state.stop_point()));
    emit(&app, state);
    Ok(state)
}

/// The minutes are up: pause the receiver the app controls, or fade out here.
fn expire(app: &tauri::AppHandle) {
    emit(app, SleepState::OFF);
    let Some(s) = app.try_state::<AppState>() else {
        return;
    };
    if !s.cast_system.pause_receiver(app.clone()) {
        s.playback().send(Command::SleepFade);
    }
}

/// Engine events that end a timer: its stop point was reached, or the queue ended.
pub fn engine_event(app: &tauri::AppHandle, s: &AppState, event: &PlayerEvent) {
    if matches!(event, PlayerEvent::Stopped { .. } | PlayerEvent::QueueEnded) {
        end_timer(app, s);
    }
}

/// A receiver moved from a track of album `from` to one of album `to`. True when that ends the
/// timer; the caller then pauses the receiver and seeks it to the start.
pub fn receiver_track(app: &tauri::AppHandle, from: Option<i64>, to: Option<i64>) -> bool {
    let Some(s) = app.try_state::<AppState>() else {
        return false;
    };
    receiver_stops(s.sleep.get().mode, from, to) && end_timer(app, &s)
}
```

- [ ] **Step 4: Let the timer pause a receiver**

`expire` pauses the receiver the app controls, through `casting_system.rs`. In that file, remove
`#[cfg(any(target_os = "android", target_os = "linux"))]` from the `remote: Remote` field of
`struct Watch` and from `remote,` in the `Watch { … }` literal in `cast_focus`, so every platform
keeps the receiver handle.

Add a helper below `impl Remote`:

```rust
fn control(command: tonearm_cast::Command) -> Control {
    Control {
        pause_history: false,
        session_id: None,
        revision: None,
        command,
    }
}
```

and use it in `dispatch` (`remote.request(Some(control(command))).await`). Then add to
`impl System`:

```rust
    /// Pauses the receiver the app controls, trying once more after 5 s. False when it controls
    /// none, so the caller fades out locally instead.
    pub fn pause_receiver(&self, app: tauri::AppHandle) -> bool {
        let Some(remote) = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|w| w.remote.clone())
        else {
            return false;
        };
        tauri::async_runtime::spawn(async move {
            for attempt in 0..2 {
                if remote
                    .request(Some(control(tonearm_cast::Command::Pause)))
                    .await
                    .is_ok()
                {
                    return;
                }
                if attempt == 0 {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
            use tauri::Emitter;
            let _ = app.emit("sleep-error", "The sleep timer couldn't pause the receiver.");
        });
        true
    }
```

- [ ] **Step 5: Wire it into `AppState` and the commands**

In `lib.rs`:
- Add the field `sleep: Arc<sleep::Sleep>,` to `struct AppState` and `sleep: Arc::default(),`
  to the `app.manage(AppState { … })` literal.
- In `start_playback`, inside `if let Some(s) = handle.try_state::<AppState>() { … }`, add after
  `history::engine_event(&s, &e);`:

```rust
            sleep::engine_event(&handle, &s, &e);
```

- Register `sleep::sleep_get, sleep::sleep_set,` in `generate_handler!` after the `history::`
  commands.

- [ ] **Step 6: Run the tests and clippy**

Run: `cargo test -p tonearm-app sleep:: && cargo clippy -p tonearm-app --all-targets -- -D warnings`
Expected: all pass, no warnings.

- [ ] **Step 7: Commit**

```bash
git add apps/tonearm-app/src-tauri/src
git commit -m "feat(app): run the sleep timer natively so it keeps going with the screen off

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 4: Receivers stop at a track or album end

**Files:**
- Modify: `apps/tonearm-app/src-tauri/src/casting_system.rs`

**Interfaces:**
- Consumes: `sleep::receiver_track` and the `control` helper (Task 3).

- [ ] **Step 1: Pause the receiver when it moves on**

In `monitor`, add `let mut album: Option<i64> = None;` next to `let mut track_id = None;`.
Inside `if let Ok(track) = blocking(…).await {`, before `track_id = current;`, add:

```rust
                    let next_album = track["album"]["id"].as_i64();
                    if track_id.is_some() && crate::sleep::receiver_track(&app, album, next_album) {
                        let _ = remote
                            .request(Some(control(tonearm_cast::Command::Pause)))
                            .await;
                        let _ = remote
                            .request(Some(control(tonearm_cast::Command::Seek {
                                position_ms: 0,
                            })))
                            .await;
                    }
                    album = next_album;
```

Remove the now-unneeded `#[cfg(not(target_os = "linux"))] let _ = &app;` lines in `monitor` if
clippy reports them as redundant.

- [ ] **Step 2: Build, lint and test**

Run: `cargo clippy -p tonearm-app --all-targets -- -D warnings && cargo test -p tonearm-app`
Expected: no warnings, all pass. Receiver behaviour goes on the manual checklist (Task 10).

- [ ] **Step 3: Commit**

```bash
git add apps/tonearm-app/src-tauri/src/casting_system.rs
git commit -m "feat(cast): stop receivers at the end of a track or album for the sleep timer

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: `SleepTimer` component and Now playing slot

**Files:**
- Create: `ui/packages/design/src/components/SleepTimer.tsx`
- Create: `ui/packages/design/src/components/sleepTimer.test.tsx`
- Modify: `ui/packages/design/src/components/NowPlayingView.tsx`
- Modify: `ui/packages/design/src/styles/components.css`
- Modify: `ui/packages/design/src/index.ts`
- Modify: `ui/packages/design/gallery/main.tsx`

**Interfaces:**
- Produces: `SleepTimerState { mode: "off" | "minutes" | "track" | "album"; endsAt: number | null }`,
  `SleepChoice`, `sleepRemaining(state, now): string | null`,
  `SleepTimer({ state, onChoose, sheet? })`; `NowPlayingView`/`MobileNowPlaying` prop
  `sleepTimer?: ReactNode`.

- [ ] **Step 1: Write the failing tests**

Create `ui/packages/design/src/components/sleepTimer.test.tsx`:

```tsx
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { SleepTimer, sleepRemaining } from "./SleepTimer";

afterEach(cleanup);

describe("sleep timer", () => {
  it("says what's left", () => {
    expect(sleepRemaining({ mode: "off", endsAt: null }, 0)).toBeNull();
    expect(sleepRemaining({ mode: "minutes", endsAt: 23 * 60_000 - 5_000 }, 0)).toBe("23 min");
    expect(sleepRemaining({ mode: "minutes", endsAt: 1_000 }, 0)).toBe("1 min");
    expect(sleepRemaining({ mode: "track", endsAt: null }, 0)).toBe("End of track");
    expect(sleepRemaining({ mode: "album", endsAt: null }, 0)).toBe("End of album");
  });

  it("offers the choices and sets one", async () => {
    const choose = vi.fn();
    render(<SleepTimer state={{ mode: "off", endsAt: null }} onChoose={choose} sheet />);
    await userEvent.click(screen.getByRole("button", { name: "Sleep timer" }));
    const items = screen.getAllByRole("menuitem").map((i) => i.textContent);
    expect(items).toEqual(["15 min", "30 min", "45 min", "60 min", "End of track", "End of album"]);
    await userEvent.click(screen.getByRole("menuitem", { name: "30 min" }));
    expect(choose).toHaveBeenCalledWith({ mode: "minutes", minutes: 30 });
  });

  it("shows a running timer and offers to cancel it", async () => {
    const choose = vi.fn();
    render(<SleepTimer state={{ mode: "track", endsAt: null }} onChoose={choose} sheet />);
    const button = screen.getByRole("button", { name: "Sleep timer: End of track" });
    expect(button.getAttribute("aria-pressed")).toBe("true");
    expect(button.textContent).toContain("End of track");
    await userEvent.click(button);
    await userEvent.click(screen.getByRole("menuitem", { name: "Cancel timer" }));
    expect(choose).toHaveBeenCalledWith({ mode: "off" });
  });
});
```

- [ ] **Step 2: Run them to verify they fail**

Run: `pnpm --filter @tonearm/design exec vitest run src/components/sleepTimer.test.tsx`
Expected: FAIL: cannot resolve `./SleepTimer`.

- [ ] **Step 3: Implement the component**

Create `ui/packages/design/src/components/SleepTimer.tsx`:

```tsx
import { Moon } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, IconButton } from "./Button";
import { ItemMenu, type MenuAction, type MenuPoint } from "./ItemMenu";

export interface SleepTimerState {
  mode: "off" | "minutes" | "track" | "album";
  /** When a minutes timer runs out, in Unix milliseconds. */
  endsAt: number | null;
}

export type SleepChoice =
  | { mode: "minutes"; minutes: 15 | 30 | 45 | 60 }
  | { mode: "track" }
  | { mode: "album" }
  | { mode: "off" };

const MINUTES = [15, 30, 45, 60] as const;

/** What's left of a timer, e.g. "23 min" or "End of track"; null when none is set. */
export function sleepRemaining(state: SleepTimerState, now: number): string | null {
  switch (state.mode) {
    case "track":
      return "End of track";
    case "album":
      return "End of album";
    case "minutes":
      return state.endsAt === null
        ? null
        : `${Math.max(1, Math.ceil((state.endsAt - now) / 60_000))} min`;
    default:
      return null;
  }
}

/** Counts down once every 15 s; remounted for every new timer so it starts from now. */
function useNow(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 15_000);
    return () => clearInterval(t);
  }, []);
  return now;
}

function Running({
  state,
  onOpen,
}: {
  state: SleepTimerState;
  onOpen: (at: MenuPoint) => void;
}) {
  const left = sleepRemaining(state, useNow()) ?? "";
  return (
    <Button
      variant="ghost"
      size="sm"
      className="ta-sleep-timer"
      icon={<Moon size={18} />}
      aria-pressed
      aria-label={`Sleep timer: ${left}`}
      aria-haspopup="menu"
      onClick={(e) => {
        const r = e.currentTarget.getBoundingClientRect();
        onOpen({ x: r.left, y: r.bottom + 4, touch: false });
      }}
    >
      {left}
    </Button>
  );
}

/** The moon button in Now playing and its menu of sleep timer choices. */
export function SleepTimer({
  state,
  onChoose,
  sheet = false,
}: {
  state: SleepTimerState;
  onChoose: (choice: SleepChoice) => void;
  /** Open the menu as a bottom sheet, as on phones. */
  sheet?: boolean;
}) {
  const [at, setAt] = useState<MenuPoint | null>(null);
  const [open, setOpen] = useState(false);
  const show = (point: MenuPoint) => {
    setAt(point);
    setOpen(true);
  };
  const action = (label: string, choice: SleepChoice): MenuAction => ({
    label,
    onSelect: () => onChoose(choice),
  });
  const groups: MenuAction[][] = [
    MINUTES.map((minutes) => action(`${minutes} min`, { mode: "minutes", minutes })),
    [action("End of track", { mode: "track" }), action("End of album", { mode: "album" })],
    state.mode === "off" ? [] : [action("Cancel timer", { mode: "off" })],
  ];
  return (
    <>
      {state.mode === "off" ? (
        <IconButton
          label="Sleep timer"
          icon={<Moon size={20} />}
          aria-haspopup="menu"
          onClick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            show({ x: r.left, y: r.bottom + 4, touch: false });
          }}
        />
      ) : (
        <Running key={`${state.mode}:${state.endsAt}`} state={state} onOpen={show} />
      )}
      <ItemMenu
        open={open}
        onClose={() => setOpen(false)}
        title="Sleep timer"
        groups={groups}
        at={at}
        sheet={sheet}
      />
    </>
  );
}
```

Check `Button` passes `aria-pressed` through (`...rest` spreads onto `<button>`; it does).

- [ ] **Step 4: Run the tests**

Run: `pnpm --filter @tonearm/design exec vitest run src/components/sleepTimer.test.tsx`
Expected: 3 passed. If the sheet's `Dialog` needs `showModal`, follow the stub other sheet tests
use in `itemMenu.test.tsx`.

- [ ] **Step 5: Add the Now playing slot**

In `NowPlayingView.tsx`, add to `interface Shared` after `favourite?`:

```tsx
  /** The sleep timer button, when the app has one. */
  sleepTimer?: ReactNode;
```

(import `type ReactNode` from `react` if it isn't already). In `NowPlayingView`, inside
`<header className="ta-np-view__bar">`, after the close `IconButton`, add `{props.sleepTimer}`.
In `MobileNowPlaying`, inside `<div className="ta-np-mobile__actions">`, add `{props.sleepTimer}`
just before the `Details` `IconButton`.

In `styles/components.css`, change `.ta-np-view__bar` to:

```css
.ta-np-view__bar {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  justify-content: space-between;
}
```

and append:

```css
.ta-sleep-timer {
  font-variant-numeric: tabular-nums;
}
```

Add a test to `views.test.tsx` in the existing Now playing describe block (reuse its `shared`
props):

```tsx
  it("shows the sleep timer slot on desktop and phone", () => {
    const slot = <button type="button">Sleep timer slot</button>;
    const { unmount } = render(
      <NowPlayingView {...shared} sleepTimer={slot} tab="queue" onTabChange={() => {}} />,
    );
    expect(screen.getByRole("button", { name: "Sleep timer slot" })).toBeTruthy();
    unmount();
    render(<MobileNowPlaying {...shared} sleepTimer={slot} onPlayPause={() => {}} />);
    expect(screen.getByRole("button", { name: "Sleep timer slot" })).toBeTruthy();
  });
```

- [ ] **Step 6: Export and add to the gallery**

In `src/index.ts` add `export * from "./components/SleepTimer";`.

In `gallery/main.tsx`, find where the desktop `NowPlayingView` demo is rendered and pass
`sleepTimer={<SleepDemo />}`, with this component added near `YouDemo`:

```tsx
function SleepDemo() {
  const [state, setState] = useState<SleepTimerState>({ mode: "off", endsAt: null });
  return (
    <SleepTimer
      state={state}
      onChoose={(c) =>
        setState(
          c.mode === "minutes"
            ? { mode: "minutes", endsAt: Date.now() + c.minutes * 60_000 }
            : { mode: c.mode, endsAt: null },
        )
      }
    />
  );
}
```

(import `SleepTimer` and `type SleepTimerState` from `../src`). Pass the same to the mobile demo
with `sheet`.

- [ ] **Step 7: Run the design checks**

Run: `pnpm --filter @tonearm/design lint && pnpm --filter @tonearm/design typecheck && pnpm --filter @tonearm/design test && pnpm tokens:check`
Expected: all pass. Then look at the gallery (`pnpm --filter @tonearm/design dev`) at desktop
and phone widths: the moon sits at the end of the desktop top bar and in the phone action row,
and a running timer shows "30 min".

- [ ] **Step 8: Commit**

```bash
git add ui/packages/design
git commit -m "feat(design): sleep timer button and menu in Now playing

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 6: App wiring for the timer

**Files:**
- Modify: `apps/tonearm-app/src/bridge.ts`
- Create: `apps/tonearm-app/src/sleep.ts`
- Create: `apps/tonearm-app/src/sleep.test.tsx`
- Modify: `apps/tonearm-app/src/TonearmApp.tsx`

**Interfaces:**
- Consumes: commands `sleep_get`, `sleep_set`, events `sleep`, `sleep-error` (Task 3);
  `SleepTimer`, `SleepTimerState`, `SleepChoice` (Task 5).
- Produces: `bridge.sleep`; `useSleepTimer(): { state: SleepTimerState; choose: (c: SleepChoice) => void } | null`.

- [ ] **Step 1: Add the bridge wrapper**

In `bridge.ts`, import `type SleepTimerState` from `@tonearm/design` in the existing import, and
add after `export const history = { … };`:

```ts
export const sleep = {
  get: () => invoke<SleepTimerState>("sleep_get"),
  set: (mode: SleepTimerState["mode"], minutes?: number) =>
    invoke<SleepTimerState>("sleep_set", { mode, minutes }),
  listen: (cb: (state: SleepTimerState) => void) =>
    listen<SleepTimerState>("sleep", (e) => cb(e.payload)),
  onError: (cb: (message: string) => void) => listen<string>("sleep-error", (e) => cb(e.payload)),
};
```

- [ ] **Step 2: Write the failing hook test**

Create `apps/tonearm-app/src/sleep.test.tsx`:

```tsx
import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";

const set = vi.fn((mode: string, minutes?: number) =>
  Promise.resolve({ mode, endsAt: minutes ? 99 : null }),
);
vi.mock("./bridge", async (original) => ({
  ...(await original<typeof import("./bridge")>()),
  inTauri: () => true,
  sleep: {
    get: () => Promise.resolve({ mode: "off", endsAt: null }),
    set,
    listen: () => Promise.resolve(() => {}),
    onError: () => Promise.resolve(() => {}),
  },
}));

const { useSleepTimer } = await import("./sleep");

afterEach(cleanup);

function Probe() {
  const timer = useSleepTimer();
  if (!timer) return <p>none</p>;
  return (
    <button type="button" onClick={() => timer.choose({ mode: "minutes", minutes: 45 })}>
      {timer.state.mode}
    </button>
  );
}

it("loads the timer and sets a new one", async () => {
  render(<Probe />);
  const button = await screen.findByRole("button", { name: "off" });
  button.click();
  await waitFor(() => expect(screen.getByRole("button", { name: "minutes" })).toBeTruthy());
  expect(set).toHaveBeenCalledWith("minutes", 45);
});
```

Run: `pnpm --filter @tonearm/app exec vitest run src/sleep.test.tsx`
Expected: FAIL: cannot resolve `./sleep`.

- [ ] **Step 3: Implement the hook**

Create `apps/tonearm-app/src/sleep.ts`:

```ts
/** The sleep timer runs in native code; this follows it and changes it. */
import { useCallback, useEffect, useState } from "react";
import type { SleepChoice, SleepTimerState } from "@tonearm/design";
import { errorText, inTauri, sleep } from "./bridge";
import { useNoticeStore } from "./notices";

export function useSleepTimer(): {
  state: SleepTimerState;
  choose: (choice: SleepChoice) => void;
} | null {
  const [state, setState] = useState<SleepTimerState | null>(null);
  const notices = useNoticeStore();
  useEffect(() => {
    if (!inTauri()) return;
    let live = true;
    sleep.get().then(
      (s) => {
        if (live) setState(s);
      },
      () => undefined,
    );
    const stops = [
      sleep.listen((s) => setState(s)),
      sleep.onError((message) => notices?.show({ id: "sleep", message, tone: "problem" })),
    ];
    return () => {
      live = false;
      for (const stop of stops) void stop.then((unlisten) => unlisten());
    };
  }, [notices]);
  const choose = useCallback(
    (choice: SleepChoice) => {
      sleep.set(choice.mode, choice.mode === "minutes" ? choice.minutes : undefined).then(
        setState,
        (e: unknown) => notices?.show({ id: "sleep", message: errorText(e), tone: "problem" }),
      );
    },
    [notices],
  );
  return state && { state, choose };
}
```

Run: `pnpm --filter @tonearm/app exec vitest run src/sleep.test.tsx`
Expected: 1 passed.

- [ ] **Step 4: Show it in Now playing**

In `TonearmApp.tsx`:
- Import `SleepTimer` from `@tonearm/design` and `useSleepTimer` from `./sleep`.
- In `Connected`, near `const notices = useNoticeStore();`:

```tsx
  const sleepTimer = useSleepTimer();
  const sleepButton = sleepTimer ? (
    <SleepTimer state={sleepTimer.state} onChoose={sleepTimer.choose} sheet={narrow} />
  ) : undefined;
```

  (if `narrow` is declared later in `Connected`, place these lines after it).
- Pass `sleepTimer={sleepButton}` to `<MobileNowPlaying …>` (line ~1266) and
  `<NowPlayingView …>` (line ~1485).

- [ ] **Step 5: Run the app checks**

Run: `pnpm lint && pnpm typecheck && pnpm test`
Expected: all pass.

- [ ] **Step 6: Commit**

```bash
git add apps/tonearm-app/src
git commit -m "feat(app): sleep timer in Now playing

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 7: Favourites for native code

**Files:**
- Create: `apps/tonearm-app/src-tauri/src/favourites.rs`
- Modify: `apps/tonearm-app/src-tauri/src/lib.rs`
- Modify: `apps/tonearm-app/src/listening.ts`, `apps/tonearm-app/src/listening.test.ts`
- Modify: `apps/tonearm-app/src/bridge.ts`, `apps/tonearm-app/src/TonearmApp.tsx`

**Interfaces:**
- Produces: `favourites::{Reported, Heart, Favourites, media_favourites, toggle}`;
  `AppState.favourites: favourites::Favourites`; command `media_favourites({favourites:
  {server, device, serverWritable}})`; event `favourites` with payload `"server"` or `"device"`;
  TS `reportFavourites(store, send) => () => void`, `bridge.media`.
- Task 8 calls `favourites::toggle(app, id)` and `AppState.favourites.heart(id)`, and defines
  `crate::android::refresh_heart()` which `media_favourites` calls on Android.

- [ ] **Step 1: Write the failing Rust tests**

Create `apps/tonearm-app/src-tauri/src/favourites.rs` with:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hearts_follow_the_reported_ids() {
        let f = Favourites::default();
        f.replace(Reported {
            server: vec![3],
            device: vec![-4],
            server_writable: false,
        });
        assert_eq!(f.heart(3), Heart { on: true, enabled: false });
        assert_eq!(f.heart(-4), Heart { on: true, enabled: true });
        assert_eq!(f.heart(5), Heart { on: false, enabled: false });
        f.set(-4, false);
        assert!(!f.heart(-4).on);
    }

    #[test]
    fn reads_the_web_views_report() {
        let r: Reported = serde_json::from_value(serde_json::json!({
            "server": [1], "device": [], "serverWritable": true
        }))
        .unwrap();
        assert!(r.server_writable);
    }
}
```

Add `mod favourites;` to `lib.rs` after `mod downloads;`.

Run: `cargo test -p tonearm-app favourites::`
Expected: compile errors.

- [ ] **Step 2: Implement it**

Above the tests in `favourites.rs`:

```rust
//! The favourite tracks the web view last reported, so the Android lock screen can show and
//! change the heart while the web view sleeps.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager};

use crate::AppState;

/// Sent by the web view whenever its favourites change.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reported {
    pub server: Vec<i64>,
    pub device: Vec<i64>,
    /// False without a server account: server tracks can't be changed.
    pub server_writable: bool,
}

/// The heart for one track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Heart {
    pub on: bool,
    pub enabled: bool,
}

#[derive(Default)]
struct Inner {
    tracks: HashSet<i64>,
    server_writable: bool,
}

#[derive(Default)]
pub struct Favourites(Mutex<Inner>);

impl Favourites {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn replace(&self, reported: Reported) {
        let mut inner = self.lock();
        inner.tracks = reported.server.into_iter().chain(reported.device).collect();
        inner.server_writable = reported.server_writable;
    }

    /// Device tracks have negative ids and can always be changed.
    pub fn heart(&self, id: i64) -> Heart {
        let inner = self.lock();
        Heart {
            on: inner.tracks.contains(&id),
            enabled: id < 0 || inner.server_writable,
        }
    }

    pub fn set(&self, id: i64, on: bool) {
        let mut inner = self.lock();
        if on {
            inner.tracks.insert(id);
        } else {
            inner.tracks.remove(&id);
        }
    }
}

#[tauri::command]
pub(super) fn media_favourites(s: tauri::State<'_, AppState>, favourites: Reported) {
    s.favourites.replace(favourites);
    #[cfg(target_os = "android")]
    crate::android::refresh_heart();
}

/// Adds or removes a track as the web view's heart does, and emits `favourites` with the
/// library that changed so the web view refreshes. Returns whether it is now a favourite.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub async fn toggle(app: tauri::AppHandle, id: i64) -> Result<bool, String> {
    let on = {
        let s = app.state::<AppState>();
        let heart = s.favourites.heart(id);
        if !heart.enabled {
            return Err("Changing server favourites needs the server.".into());
        }
        s.favourites.set(id, !heart.on);
        !heart.on
    };
    let method = if on { "PUT" } else { "DELETE" };
    let path = format!("favourites/track/{id}");
    let result = if id < 0 {
        let device = app.state::<AppState>().device.clone();
        device
            .listening_request(method, &path, None)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    } else {
        crate::blocking(app.clone(), move |s| s.server.send(method, &path, None))
            .await
            .map(|_| ())
    };
    match result {
        Ok(()) => {
            let _ = app.emit("favourites", if id < 0 { "device" } else { "server" });
            Ok(on)
        }
        Err(e) => {
            app.state::<AppState>().favourites.set(id, !on);
            Err(e)
        }
    }
}
```

In `lib.rs`: add `favourites: favourites::Favourites,` to `AppState`, `favourites:
favourites::Favourites::default(),` to the literal, and register `favourites::media_favourites,`
in `generate_handler!`. On Android `crate::android::refresh_heart` is added in Task 8; until then
build only on the host.

Run: `cargo test -p tonearm-app favourites:: && cargo clippy -p tonearm-app --all-targets -- -D warnings`
Expected: 2 passed, no warnings.

- [ ] **Step 3: Write the failing TS test**

In `apps/tonearm-app/src/listening.test.ts`, add `reportFavourites` to the destructured
`await import("./listening")`, and add inside `describe("favourites", …)`:

```ts
  it("reports favourite tracks to native code whenever they change", async () => {
    const send = vi.fn((method: string, path: string) =>
      Promise.resolve(path === "favourites/ids" ? ids([3]) : null),
    );
    const api = makeListeningApi(send as never);
    const store = new FavouriteStore({ server: api, device: makeListeningApi(vi.fn() as never) });
    const sent: unknown[] = [];
    const stop = reportFavourites(store, (r) => sent.push(r));
    expect(sent).toEqual([{ server: [], device: [], serverWritable: true }]);
    await store.refresh("server");
    expect(sent.at(-1)).toEqual({ server: [3], device: [], serverWritable: true });
    stop();
    await store.refresh("server");
    expect(sent).toHaveLength(2);
  });
```

Run: `pnpm --filter @tonearm/app exec vitest run src/listening.test.ts`
Expected: FAIL: `reportFavourites` is not exported.

- [ ] **Step 4: Implement the report and wire it**

In `listening.ts`, after the `FavouriteStore` class:

```ts
/** What native code needs for the lock-screen heart. */
export interface FavouriteReport {
  server: number[];
  device: number[];
  serverWritable: boolean;
}

/** Sends the favourite tracks now and whenever they change; returns a function that stops. */
export function reportFavourites(
  store: FavouriteStore,
  send: (report: FavouriteReport) => void,
): () => void {
  const report = () =>
    send({
      server: [...store.ids("server").tracks],
      device: [...store.ids("device").tracks],
      serverWritable: store.canChange(1),
    });
  report();
  const unsubscribe = store.subscribe(report);
  return () => {
    unsubscribe();
  };
}
```

In `bridge.ts`, after `sleep`:

```ts
export const media = {
  favourites: (favourites: { server: number[]; device: number[]; serverWritable: boolean }) =>
    invoke<undefined>("media_favourites", { favourites }),
  /** Native code changed a favourite (from the lock screen); refresh that library. */
  onFavourites: (cb: (scope: "server" | "device") => void) =>
    listen<"server" | "device">("favourites", (e) => cb(e.payload)),
};
```

In `TonearmApp.tsx` `Stores`, after the effect that refreshes favourites:

```tsx
  useEffect(() => {
    if (!inTauri()) return;
    const stop = reportFavourites(favourites, (report) => {
      void media.favourites(report).catch(() => undefined);
    });
    const unlisten = media.onFavourites((scope) => {
      void favourites.refresh(scope).catch(() => undefined);
    });
    return () => {
      stop();
      void unlisten.then((u) => u());
    };
  }, [favourites]);
```

(import `inTauri`, `media` from `./bridge` and `reportFavourites` from `./listening`).

- [ ] **Step 5: Run the checks**

Run: `pnpm lint && pnpm typecheck && pnpm test && cargo clippy -p tonearm-app --all-targets -- -D warnings`
Expected: all pass.

- [ ] **Step 6: Commit**

```bash
git add apps/tonearm-app/src apps/tonearm-app/src-tauri/src/favourites.rs apps/tonearm-app/src-tauri/src/lib.rs
git commit -m "feat(app): share favourite tracks with native code for the lock screen

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 8: Lock-screen buttons and Signal Path line (Android)

**Files:**
- Create: `apps/tonearm-app/src-tauri/gen/android/app/src/main/java/io/github/azazel55605/tonearm/MediaExtras.kt`
- Create: `apps/tonearm-app/src-tauri/gen/android/app/src/test/java/io/github/azazel55605/tonearm/MediaExtrasTest.kt`
- Create: `…/app/src/main/res/drawable/ic_media_favourite.xml`, `ic_media_favourite_on.xml`,
  `ic_media_shuffle_on.xml`, `ic_media_shuffle_off.xml`
- Modify: `…/PlaybackService.kt`
- Modify: `apps/tonearm-app/src-tauri/src/android/media.rs`, `apps/tonearm-app/src-tauri/src/android.rs`

**Interfaces:**
- Consumes: `favourites::toggle`, `AppState.favourites.heart` (Task 7).
- Produces: `android::refresh_heart()`; Kotlin media events `{"type":"favourite","heart":{on,enabled}|null}`
  and `{"type":"modes","shuffle":bool}`; controls `"favourite"` and `"shuffle"`.

- [ ] **Step 1: Write the failing Kotlin test**

Create `MediaExtrasTest.kt`:

```kotlin
package io.github.azazel55605.tonearm

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class MediaExtrasTest {
    @Test
    fun favouriteThenShuffleWhilePlayingHere() {
        val actions = extraActions(Heart(on = false, enabled = true), shuffle = true, casting = false)
        assertEquals(listOf("favourite", "shuffle"), actions.map { it.command })
        assertEquals("Add to favourites", actions[0].label)
        assertEquals("Turn shuffle off", actions[1].label)
    }

    @Test
    fun receiversHideShuffleAndLockedHeartsHide() {
        assertEquals(emptyList<ExtraAction>(), extraActions(Heart(on = true, enabled = false), shuffle = false, casting = true))
        assertEquals("Remove from favourites", extraActions(Heart(on = true, enabled = true), false, true).single().label)
    }

    @Test
    fun readsTheHeartEvent() {
        assertEquals(Heart(on = true, enabled = false), Heart.read(JSONObject("""{"on":true,"enabled":false}""")))
        assertNull(Heart.read(null))
    }
}
```

- [ ] **Step 2: Add `MediaExtras.kt` and the icons**

```kotlin
package io.github.azazel55605.tonearm

import org.json.JSONObject

/** The current track's heart: whether it is a favourite and whether it can be changed. */
internal data class Heart(val on: Boolean, val enabled: Boolean) {
    companion object {
        fun read(value: JSONObject?): Heart? = value?.let { Heart(it.optBoolean("on"), it.optBoolean("enabled")) }
    }
}

/** A button next to the transport controls; [command] goes to `AudioBridge.control`. */
internal data class ExtraAction(val command: String, val label: String, val icon: Int)

/** Favourite, then shuffle. A heart that can't change is left out; receivers don't follow shuffle. */
internal fun extraActions(heart: Heart?, shuffle: Boolean, casting: Boolean): List<ExtraAction> = buildList {
    if (heart != null && heart.enabled) {
        add(if (heart.on) ExtraAction("favourite", "Remove from favourites", R.drawable.ic_media_favourite_on)
            else ExtraAction("favourite", "Add to favourites", R.drawable.ic_media_favourite))
    }
    if (!casting) {
        add(if (shuffle) ExtraAction("shuffle", "Turn shuffle off", R.drawable.ic_media_shuffle_on)
            else ExtraAction("shuffle", "Turn shuffle on", R.drawable.ic_media_shuffle_off))
    }
}
```

`res/drawable/ic_media_favourite.xml` (outline heart):

```xml
<?xml version="1.0" encoding="utf-8"?>
<!-- Tinted by the system media controls. -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="24dp" android:height="24dp" android:viewportWidth="24" android:viewportHeight="24">
    <path android:strokeColor="#FFFFFFFF" android:strokeWidth="2" android:strokeLineCap="round"
        android:strokeLineJoin="round"
        android:pathData="M19,14c1.49,-1.46 3,-3.21 3,-5.5A5.5,5.5 0,0 0,16.5 3c-1.76,0 -3,0.5 -4.5,2 -1.5,-1.5 -2.74,-2 -4.5,-2A5.5,5.5 0,0 0,2 8.5c0,2.3 1.5,4.05 3,5.5l7,7Z" />
</vector>
```

`ic_media_favourite_on.xml`: the same file with `android:fillColor="#FFFFFFFF"` added to the path.

`ic_media_shuffle_on.xml`:

```xml
<?xml version="1.0" encoding="utf-8"?>
<!-- Tinted by the system media controls. -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="24dp" android:height="24dp" android:viewportWidth="24" android:viewportHeight="24">
    <path android:strokeColor="#FFFFFFFF" android:strokeWidth="2" android:strokeLineCap="round"
        android:strokeLineJoin="round"
        android:pathData="M18,14l4,4l-4,4M18,2l4,4l-4,4M2,18h1.97a4,4 0,0 0,3.3 -1.7l5.45,-7.6a4,4 0,0 1,3.3 -1.7H22M2,6h1.97a4,4 0,0 1,3.29 1.72l0.44,0.64M22,18h-6.04a4,4 0,0 1,-3.3 -1.8l-0.36,-0.45" />
</vector>
```

`ic_media_shuffle_off.xml`: the same with `android:strokeAlpha="0.45"` on the path.

- [ ] **Step 3: Use them in `PlaybackService.kt`**

- In the companion, add `private var heart: Heart? = null` and `private var shuffle = false`.
- In `update`'s `when`, add:

```kotlin
                    "favourite" -> {
                        heart = Heart.read(event.optJSONObject("heart"))
                        instance?.refresh()
                    }
                    "modes" -> {
                        shuffle = event.optBoolean("shuffle")
                        instance?.refresh()
                    }
```

- In the `MediaSession.Callback`, add
  `override fun onCustomAction(action: String, extras: android.os.Bundle?) = AudioBridge.control(action)`.
- In `publishPosition`, build the state in a variable and add the custom actions:

```kotlin
        val builder = PlaybackState.Builder()
            .setActions(PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE or
                PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS or
                PlaybackState.ACTION_SEEK_TO or PlaybackState.ACTION_STOP)
            .setState(mode, position, if (mode == PlaybackState.STATE_PLAYING) 1f else 0f, SystemClock.elapsedRealtime())
        for (extra in extraActions(heart, shuffle, castMode != null)) {
            builder.addCustomAction(PlaybackState.CustomAction.Builder(extra.command, extra.label, extra.icon).build())
        }
        session.setPlaybackState(builder.build())
```

- In `notification()`, add `.setSubText(if (hasTrack) signal.text else null)` after
  `.setContentText(artist)`, and after the Next action add the extras (the compact view stays
  `0, 1, 2`):

```kotlin
            .apply { extraActions(heart, shuffle, castMode != null).forEach { addAction(action(it.command, it.icon, it.label)) } }
```

Also refresh the notification when the signal changes: in `update`'s `"signal"` branch add
`if (state != "stopped") instance?.notifyPlayer()`.

- [ ] **Step 4: Rust side: heart, shuffle and controls**

In `android/media.rs`:
- Add `shuffle: bool,` and `cast_track_id: Option<i64>,` to `struct Session` and
  `shuffle: false, cast_track_id: None,` to the `SESSION` initialiser.
- Add:

```rust
/// The track the lock screen shows: the receiver's while casting, otherwise this player's.
fn current_track_id() -> Option<i64> {
    let casting = APP
        .get()
        .and_then(Manager::try_state::<AppState>)
        .is_some_and(|s| s.cast_system.active());
    let s = session();
    if casting {
        s.cast_track_id
    } else {
        s.current().and_then(|t| t["id"].as_i64())
    }
}

/// Sends the current track's heart to the media session.
pub fn refresh_heart() {
    let heart = current_track_id().and_then(|id| {
        APP.get()?
            .try_state::<AppState>()
            .map(|s| s.favourites.heart(id))
    });
    publish(&json!({"type": "favourite", "heart": heart}));
}
```

- In `control`, replace the `_ => return,` arm handling with:

```rust
        "shuffle" => Command::SetShuffle(!session().shuffle),
        "favourite" => {
            if let (Some(app), Some(id)) = (APP.get().cloned(), current_track_id()) {
                tauri::async_runtime::spawn(async move {
                    let _ = crate::favourites::toggle(app, id).await;
                    refresh_heart();
                });
            }
            return;
        }
        _ => return,
```

- In `cast_track`, set `s.cast_track_id = t["id"].as_i64();` in the existing `session()` block,
  and call `refresh_heart();` after `publish(…)`.
- In `event`, change the `PlayerEvent::Modes { .. }` part of the `None` arm to its own arm:

```rust
        PlayerEvent::Modes { shuffle, .. } => {
            s.shuffle = *shuffle;
            Some(json!({"type": "modes", "shuffle": shuffle}))
        }
```

  and after the `if let Some(n) = notification … { publish(&n); }` block add:

```rust
    if matches!(event, PlayerEvent::Track { .. }) {
        refresh_heart();
    }
```

- In `android.rs`, add `refresh_heart` to the `pub use media::{…}` list.

- [ ] **Step 5: Android build and Kotlin tests**

Run (Android build, see Global Constraints):
`pnpm --filter @tonearm/app tauri android build --debug --target aarch64 --apk` and
`./gradlew :app:testDebugUnitTest` in `apps/tonearm-app/src-tauri/gen/android`.
Expected: builds; `MediaExtrasTest` passes. On the host also run
`cargo clippy --workspace --all-targets -- -D warnings`.

- [ ] **Step 6: Commit**

```bash
git add apps/tonearm-app/src-tauri
git commit -m "feat(android): favourite and shuffle buttons and the Signal Path on the lock screen

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 9: Quick Settings tile (Android)

**Files:**
- Create: `…/java/io/github/azazel55605/tonearm/TonearmTile.kt`
- Modify: `…/MediaExtras.kt`, `…/MediaExtrasTest.kt`, `…/PlaybackService.kt`, `…/AudioBridge.kt`,
  `…/AndroidManifest.xml`
- Modify: `apps/tonearm-app/src-tauri/src/android.rs`, `apps/tonearm-app/src-tauri/src/lib.rs`
- Modify: `apps/tonearm-app/src/bridge.ts`, `apps/tonearm-app/src/SoundSettings.tsx`,
  `apps/tonearm-app/src/SoundSettings.test.tsx`

**Interfaces:**
- Produces: `TileView.of(WidgetPlayback?)`; commands `android_tile` → `{available, added}` and
  `android_add_tile`; TS `outputs.tile()`, `outputs.addTile()`.

- [ ] **Step 1: Failing Kotlin test for the tile's look**

Add to `MediaExtrasTest.kt`:

```kotlin
    @Test
    fun theTileFollowsThePlayer() {
        val track = WidgetPlayback("Song", "Artist", "Album", null, true, WidgetSignal.read(null))
        assertEquals(TileView(true, "Song", R.drawable.ic_widget_pause, "Pause"), TileView.of(track))
        assertEquals(TileView(false, "Song", R.drawable.ic_widget_play, "Play"), TileView.of(track.copy(playing = false)))
        assertEquals(TileView(false, null, R.drawable.ic_widget_play, "Open Tonearm"), TileView.of(null))
    }
```

- [ ] **Step 2: `TileView` in `MediaExtras.kt`**

```kotlin
/** What the Quick Settings tile shows. With nothing loaded a tap opens the app. */
internal data class TileView(val active: Boolean, val subtitle: String?, val icon: Int, val description: String) {
    companion object {
        fun of(playback: WidgetPlayback?): TileView = when {
            playback == null -> TileView(false, null, R.drawable.ic_widget_play, "Open Tonearm")
            playback.playing -> TileView(true, playback.title, R.drawable.ic_widget_pause, "Pause")
            else -> TileView(false, playback.title, R.drawable.ic_widget_play, "Play")
        }
    }
}
```

- [ ] **Step 3: The tile service**

Create `TonearmTile.kt`:

```kotlin
package io.github.azazel55605.tonearm

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService

/** Play or pause from Quick Settings; opens the app when nothing is loaded. */
class TonearmTile : TileService() {
    override fun onTileAdded() = setAdded(this, true)
    override fun onTileRemoved() = setAdded(this, false)
    override fun onStartListening() = render()

    override fun onClick() {
        val playback = PlaybackService.widgetState()
        if (playback == null) {
            open()
            return
        }
        PlaybackService.controlIntent(this, if (playback.playing) "pause" else "play").send()
    }

    private fun open() {
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(PlaybackService.openApp(this))
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(Intent(this, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP))
        }
    }

    private fun render() {
        val tile = qsTile ?: return
        val view = TileView.of(PlaybackService.widgetState())
        tile.label = getString(R.string.app_name)
        tile.state = if (view.active) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        tile.icon = Icon.createWithResource(this, view.icon)
        tile.contentDescription = view.description
        if (Build.VERSION.SDK_INT >= 29) tile.subtitle = view.subtitle
        tile.updateTile()
    }

    companion object {
        private const val PREFS = "tonearm.tile"
        fun added(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean("added", false)
        fun setAdded(context: Context, value: Boolean) =
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean("added", value).apply()
        /** Asks the system to show the tile's new state. */
        fun refresh(context: Context) {
            runCatching { requestListeningState(context, ComponentName(context, TonearmTile::class.java)) }
        }
    }
}
```

In `PlaybackService.kt` `publishWidget`, after `TonearmWidget.update(…)`, add
`TonearmTile.refresh(context.applicationContext)`.

In `AndroidManifest.xml`, add after the `PlaybackService` service:

```xml
        <service android:name=".TonearmTile"
            android:label="@string/app_name"
            android:icon="@drawable/ic_widget_play"
            android:exported="true"
            android:permission="android.permission.BIND_QUICK_SETTINGS_TILE">
            <intent-filter>
                <action android:name="android.service.quicksettings.action.QS_TILE" />
            </intent-filter>
        </service>
```

and in `MainActivity`'s `<activity>`, a second intent filter so long-press opens the app:

```xml
            <intent-filter>
                <action android:name="android.service.quicksettings.action.QS_TILE_PREFERENCES" />
            </intent-filter>
```

- [ ] **Step 4: Add-to-Quick-Settings bridge**

In `AudioBridge.kt`:

```kotlin
    /** Whether Android can add the tile from the app (13+) and whether it's in Quick Settings. */
    fun tileState(): String = JSONObject()
        .put("available", Build.VERSION.SDK_INT >= 33)
        .put("added", TonearmTile.added(context)).toString()

    fun addTile() {
        if (Build.VERSION.SDK_INT < 33) return
        val manager = context.getSystemService(android.app.StatusBarManager::class.java) ?: return
        manager.requestAddTileService(
            android.content.ComponentName(context, TonearmTile::class.java),
            context.getString(R.string.app_name),
            android.graphics.drawable.Icon.createWithResource(context, R.drawable.ic_widget_play),
            context.mainExecutor,
        ) { result ->
            if (result == android.app.StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ADDED ||
                result == android.app.StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ALREADY_ADDED) {
                TonearmTile.setAdded(context, true)
            }
        }
    }
```

(`JSONObject` and `Build` are already imported in `AudioBridge.kt`; add the imports if not.)

In `android.rs`:

```rust
pub fn tile_state() -> std::result::Result<serde_json::Value, String> {
    let text = with_bridge(|env, bridge| {
        let value = env
            .call_method(bridge, jni_str!("tileState"), jni_sig!(() -> JString), &[])?
            .l()?;
        string(env, value)
    })
    .map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

pub fn add_tile() -> std::result::Result<(), String> {
    with_bridge(|env, bridge| {
        env.call_method(bridge, jni_str!("addTile"), jni_sig!(() -> void), &[])?
            .v()
    })
    .map_err(|e| e.to_string())
}
```

In `lib.rs`:

```rust
#[cfg(target_os = "android")]
#[tauri::command]
async fn android_tile(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    blocking(app, |_| android::tile_state()).await
}

#[cfg(target_os = "android")]
#[tauri::command]
fn android_add_tile() -> Result<(), String> {
    android::add_tile()
}
```

and register both in `generate_handler!` with `#[cfg(target_os = "android")]` like the other
Android commands.

- [ ] **Step 5: Failing TS test for the Settings row**

In `SoundSettings.test.tsx`, add to the `vi.mock("./bridge", …)` object, after `history`:

```ts
  outputs: {
    ...(await original<typeof Bridge>()).outputs,
    tile: () => Promise.resolve({ available: true, added: false }),
    addTile: () => {
      calls.push(["addTile", null]);
      return Promise.resolve(undefined);
    },
  },
```

and add inside `describe("sound settings in the app", …)`:

```tsx
  it("offers to add the Quick Settings tile", async () => {
    render(<CrossfadeSection />, { wrapper: SoundProvider });
    fireEvent.click(await screen.findByRole("button", { name: "Add to Quick Settings" }));
    expect(calls.at(-1)).toEqual(["addTile", null]);
  });
```

Run: `pnpm --filter @tonearm/app exec vitest run src/SoundSettings.test.tsx`
Expected: FAIL: no such button.

- [ ] **Step 6: The row**

In `bridge.ts` `outputs`, add:

```ts
  tile: () => invoke<{ available: boolean; added: boolean }>("android_tile"),
  addTile: () => invoke<undefined>("android_add_tile"),
```

In `SoundSettings.tsx`, render `<QuickSettingsTile />` after `<PauseHistory />` and add:

```tsx
/** Android 13+: adds Tonearm's tile to Quick Settings in one tap. */
function QuickSettingsTile() {
  const [tile, setTile] = useState<{ available: boolean; added: boolean } | null>(null);
  const check = useCallback(() => {
    outputs.tile().then(setTile, () => undefined);
  }, []);
  useEffect(check, [check]);
  if (!tile?.available || tile.added) return null;
  return (
    <div className="app-tile-setting">
      <p className="ta-secondary">Play and pause from Quick Settings.</p>
      <Button
        onClick={() => {
          // The system asks first; check again once the user has answered.
          void outputs.addTile().then(() => setTimeout(check, 2000), () => undefined);
        }}
      >
        Add to Quick Settings
      </Button>
    </div>
  );
}
```

(import `useCallback`, `Button`, `outputs`). In `app.css` add:

```css
.app-tile-setting {
  display: grid;
  gap: var(--ta-space-2);
  justify-items: start;
}
```

- [ ] **Step 7: Checks**

Run: `pnpm lint && pnpm typecheck && pnpm test`, then the Android build and
`./gradlew :app:testDebugUnitTest`.
Expected: all pass.

- [ ] **Step 8: Commit**

```bash
git add apps/tonearm-app
git commit -m "feat(android): Quick Settings tile for play and pause

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 10: Docs

**Files:**
- Modify: `docs/PLAN.md`
- Modify: `docs/testing/manual-checklist.md` (patch method)

- [ ] **Step 1: PLAN.md**

Add the sleep timer, Quick Settings tile and lock-screen buttons to the list of finished
features, in the same style as the neighbouring entries. Keep it general: no personal details.

- [ ] **Step 2: Manual checklist, committing only these lines**

The user may have uncommitted edits in this file. Build the change against `HEAD`:

```bash
F=docs/testing/manual-checklist.md
S=/tmp/claude-1000/s/105480008897/scratchpad   # or any scratch directory
git show HEAD:$F > $S/old.md && cp $S/old.md $S/new.md
# edit $S/new.md: add the section below
diff -u --label a/$F --label b/$F $S/old.md $S/new.md > $S/check.patch
git apply --cached $S/check.patch
# then make the same edit in the working file
```

Section to add:

```markdown
### Sleep timer, Quick Settings tile and lock screen

- [ ] Sleep timer → 15 min with the screen off on Android: after 15 minutes the music fades out
      over about 10 s and pauses; Signal Path shows "Sleep fade" during the fade only, and Play
      resumes bit-perfect.
- [ ] End of track and End of album: playback pauses at the boundary with no crossfade and the
      next track waits at its start; the moon button clears.
- [ ] The same three choices while playing on a shared receiver and on a direct receiver.
- [ ] Switching from this device to a receiver with a timer running keeps the timer.
- [ ] Quick Settings tile: tap pauses and plays (including with the app in the background),
      the subtitle shows the track, long-press opens Tonearm, and with nothing loaded a tap opens
      the app.
- [ ] Settings → Playback → Add to Quick Settings (Android 13+) adds the tile and the row goes
      away.
- [ ] Notification and lock screen: "Bit-perfect · …" line (note where it shows on this Android
      version), heart adds and removes the favourite and the app's hearts follow, shuffle turns
      on and off; shuffle is hidden while casting.
```

- [ ] **Step 3: Commit**

```bash
git add docs/PLAN.md   # the checklist hunk is already staged by git apply --cached
git commit -m "docs: sleep timer, Quick Settings tile and lock-screen checks

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```
