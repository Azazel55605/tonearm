# EQ, Crossfeed and Crossfade Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Per-output parametric/graphic EQ and Bauer crossfeed, and an optional equal-power
crossfade between tracks, all in the Rust engine, with the editor and settings in the apps.

**Architecture:** `tonearm-core::sound` holds the serialisable settings and the filter maths
(RBJ biquads, response, auto headroom). The engine's `Sink` runs a `Chain` (EQ → crossfeed →
dither) after any rate conversion, and does nothing at all when the chain is inactive, so
bit-perfect output stays bit-perfect. Crossfade mixes the outgoing and incoming tracks in the
source format before the sink, only when both have the same format. The Tauri app keeps presets
and per-output choices in `sound.json` and sends the current output's settings to the engine.
The design system gets the EQ editor, the Sound card and the crossfade setting.

**Tech Stack:** Rust 2024 (no new crates), Tauri 2 commands, Kotlin (one Android share call),
React 19, SVG, Vitest + Testing Library.

**Spec:** `docs/superpowers/specs/2026-12-12-eq-crossfeed-crossfade-design.md`

## Global Constraints

- With the chain inactive (no EQ, flat or bypassed EQ, crossfeed Off) and no fade running, the
  engine hands blocks on unchanged: no float conversion, no dither. A golden test proves it.
- DSD and DoP are never processed.
- EQ: up to 10 bands; Peak, Low shelf, High shelf; 20 Hz–20 kHz; gain −24…+24 dB; Q 0.1–10;
  preamp −24…+24 dB. Graphic: 10 Peak bands at 31, 62, 125, 250, 500, 1k, 2k, 4k, 8k, 16k Hz,
  Q 1.41, sliders ±12 dB in 0.5 dB steps.
- Crossfeed: Light 700 Hz / 4.5 dB, Medium 700 Hz / 6.0 dB, Strong 650 Hz / 9.5 dB (bs2b).
  Stereo only.
- Crossfade: off by default, 1–15 s, default 6 s, equal-power. Only on automatic track changes;
  never within one album; never across a format change; never with DSD/DoP, Repeat one, or a
  track shorter than twice the fade.
- Signal Path: Processing stage is Modified when anything is active, and its summary lists the
  active steps joined with ` · `, e.g. `EQ: Bass boost (10 bands, −6.0 dB preamp) · Crossfeed:
  Medium · Dither to 24-bit`; `Crossfade` while fading; `Clipped` once samples clip.
- Settings are per output id; crossfade is global. Stored in `<app config>/sound.json`, written
  atomically with the existing `save_json`.
- Rust: `clippy::pedantic` with `-D warnings`; no `unsafe`; no new dependencies.
- UI: colours, sizes and motion from tokens only; no status colours in these screens; the accent
  only for selection and focus. Icon-only buttons need a `label`. Copy in sentence case.
- Never edit `ui/packages/design/src/generated/`.
- Commits are small conventional commits ending with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never commit the user's uncommitted
  hunks in `docs/testing/bugs-improvements.md` or `docs/testing/manual-checklist.md`; add your
  own lines there with the patch method in Task 11.

## File Structure

**Core (`crates/tonearm-core/src/`)**
- `sound.rs` (new): `BandKind`, `Band`, `EqPreset`, `Crossfeed`, `OutputSound`, `Crossfade`,
  `SoundStore`, `SoundSettings`, `Coefficients`, built-in presets, validation, response and
  auto headroom.
- `lib.rs`: `pub mod sound;`

**Engine (`crates/tonearm-engine/src/`)**
- `process.rs`: `to_f64` and `Quantizer` pulled out of `Converter`; `Converter::process_f64`
  and `flush_f64`.
- `sound/mod.rs` (new): module root.
- `sound/eq.rs` (new): `Eq`, the biquad cascade.
- `sound/crossfeed.rs` (new): `Bs2b`.
- `sound/chain.rs` (new): `Chain`, settings → active steps → processing → Signal Path parts.
- `sound/fade.rs` (new): `FadeCheck`, `fade_frames`, `FadeMix`.
- `player.rs`: `TrackSpec.album_id`; `Command::SetSound`, `Command::SetCrossfade`; `Sink` runs
  the chain; `Engine` starts, mixes and ends fades; Processing stage from chain and fade.
- `lib.rs`: `pub mod sound;`
- `tests/sound.rs` (new): golden and end-to-end tests through `Player`.

**App (`apps/tonearm-app/src-tauri/src/`)**
- `sound.rs` (new): load `sound.json`, commands `sound_get`, `sound_set`, `sound_export`.
- `playback.rs`: `QueueTrack.album_id`; `Playback` owns the `SoundStore` and applies it on
  every output change.
- `lib.rs`: load the store at start, `AppState.sound_notice`, register commands.
- `android.rs` + `gen/android/.../AudioBridge.kt`: `shareText`.

**Design system (`ui/packages/design/src/`)**
- `sound/types.ts`, `sound/response.ts`, `sound/apo.ts`, `sound/graphic.ts` (new) + tests.
- `components/Segmented.tsx` (new): a radio-group switch.
- `components/EqCurve.tsx`, `components/GraphicEq.tsx`, `components/BandTable.tsx`,
  `components/BandSheet.tsx`, `components/EqEditor.tsx`, `components/SoundCard.tsx`,
  `components/CrossfadeSetting.tsx` (new) + `components/sound.test.tsx`.
- `styles/components.css`, `index.ts`, `gallery/main.tsx`.

**App UI (`apps/tonearm-app/src/`)**
- `bridge.ts`: `sound` API; `albumId` in queue payloads.
- `sound.ts` (new): `useSound`, `isDsd`, `soundModified`.
- `screens.tsx`: `SoundSection` in `OutputList`; `dsd` prop.
- `Settings.tsx`, `TonearmApp.tsx`: Playback section with crossfade; pass `dsd`.

**Shared fixtures**
- `fixtures/sound/store.json`, `fixtures/sound/response.json` (new).

---

### Task 1: Core sound model and filter maths

**Files:**
- Create: `crates/tonearm-core/src/sound.rs`
- Modify: `crates/tonearm-core/src/lib.rs`
- Create: `fixtures/sound/store.json`, `fixtures/sound/response.json` (generated in Step 5)

**Interfaces:**
- Produces (used by Tasks 3–6):
  - `BandKind { Peak, LowShelf, HighShelf }`, `Band { kind, freq_hz: f64, gain_db: f64, q: f64 }`
  - `EqPreset { id: String, name: String, preamp_db: f64, auto_headroom: bool, graphic: bool, bands: Vec<Band> }`
  - `Crossfeed { Off, Light, Medium, Strong }` with `bs2b() -> Option<(f64, f64)>`, `label()`
  - `OutputSound { preset: Option<String>, bypass: bool, crossfeed: Crossfeed }`
  - `Crossfade { enabled: bool, seconds: u32 }` with `seconds_if_enabled() -> Option<u32>`
  - `SoundStore { presets, outputs: BTreeMap<String, OutputSound>, crossfade }` with
    `validate()`, `resolve(output: &str) -> SoundSettings`
  - `SoundSettings { eq: Option<EqPreset>, crossfeed: Crossfeed }`
  - `Coefficients { b0, b1, b2, a1, a2 }` with `magnitude_db(freq, rate) -> f64`
  - `Band::coefficients(rate: u32) -> Coefficients`, `Band::clamped()`
  - `EqPreset::response_db(freq, rate)`, `effective_preamp_db(rate)`, `is_flat(rate)`, `validate()`
  - `builtin_presets() -> Vec<EqPreset>`, `MAX_BANDS`, `GRAPHIC_FREQS`, `GRAPHIC_Q`

- [ ] **Step 1: Write the failing tests**

Create `crates/tonearm-core/src/sound.rs` containing only the test module for now:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn band(kind: BandKind, freq_hz: f64, gain_db: f64, q: f64) -> Band {
        Band { kind, freq_hz, gain_db, q }
    }

    #[test]
    fn filters_reach_their_gain_where_the_cookbook_says() {
        let rate = 48_000;
        let peak = band(BandKind::Peak, 1000.0, 6.0, 1.0).coefficients(rate);
        assert!((peak.magnitude_db(1000.0, rate) - 6.0).abs() < 1e-9);
        assert!(peak.magnitude_db(20.0, rate).abs() < 0.1);
        let low = band(BandKind::LowShelf, 200.0, -4.0, 0.707).coefficients(rate);
        assert!((low.magnitude_db(10.0, rate) + 4.0).abs() < 0.05);
        assert!(low.magnitude_db(15_000.0, rate).abs() < 0.05);
        let high = band(BandKind::HighShelf, 4000.0, 3.0, 0.707).coefficients(rate);
        assert!((high.magnitude_db(23_000.0, rate) - 3.0).abs() < 0.05);
        assert!(high.magnitude_db(30.0, rate).abs() < 0.05);
    }

    #[test]
    fn auto_headroom_takes_off_the_largest_boost() {
        let preset = EqPreset {
            id: "t".into(),
            name: "T".into(),
            preamp_db: 0.0,
            auto_headroom: true,
            graphic: false,
            bands: vec![band(BandKind::Peak, 1000.0, 6.0, 1.0)],
        };
        assert!((preset.effective_preamp_db(48_000) + 6.0).abs() < 0.05);
        let manual = EqPreset { auto_headroom: false, preamp_db: -2.0, ..preset.clone() };
        assert!((manual.effective_preamp_db(48_000) + 2.0).abs() < 1e-12);
        let cut = EqPreset {
            bands: vec![band(BandKind::Peak, 1000.0, -6.0, 1.0)],
            ..preset
        };
        assert!(cut.effective_preamp_db(48_000).abs() < 1e-12);
    }

    #[test]
    fn flat_presets_are_inactive() {
        let flat = &builtin_presets()[0];
        assert_eq!(flat.id, "builtin:flat");
        assert!(flat.is_flat(44_100));
        assert!(!builtin_presets()[1].is_flat(44_100));
        let quieter = EqPreset { preamp_db: -3.0, auto_headroom: false, ..flat.clone() };
        assert!(!quieter.is_flat(44_100));
    }

    #[test]
    fn validation_clamps_and_truncates() {
        let mut preset = EqPreset {
            id: "t".into(),
            name: "T".into(),
            preamp_db: f64::NAN,
            auto_headroom: false,
            graphic: false,
            bands: vec![band(BandKind::Peak, 5.0, 40.0, 0.0); 12],
        };
        preset.validate();
        assert_eq!(preset.bands.len(), MAX_BANDS);
        assert_eq!(preset.bands[0], band(BandKind::Peak, 20.0, 24.0, 0.1));
        assert!(preset.preamp_db.abs() < 1e-12);
    }

    #[test]
    fn resolve_picks_the_outputs_preset_and_honours_bypass() {
        let mut store: SoundStore =
            serde_json::from_str(include_str!("../../../fixtures/sound/store.json")).unwrap();
        store.validate();
        let usb = store.resolve("hw:CARD=DAC");
        assert_eq!(usb.eq.as_ref().map(|p| p.name.as_str()), Some("Headphone correction"));
        assert_eq!(usb.crossfeed, Crossfeed::Medium);
        let speakers = store.resolve("pw:node:speakers");
        assert_eq!(speakers.eq.as_ref().map(|p| p.id.as_str()), Some("builtin:bass-boost"));
        assert_eq!(store.resolve("bypassed").eq, None);
        assert_eq!(store.resolve("unknown"), SoundSettings::default());
        assert_eq!(store.crossfade.seconds_if_enabled(), Some(8));
        assert_eq!(Crossfade::default().seconds_if_enabled(), None);
    }

    #[test]
    fn response_matches_the_shared_fixture() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/sound/response.json")).unwrap();
        let preset: EqPreset = serde_json::from_value(fixture["preset"].clone()).unwrap();
        let rate = u32::try_from(fixture["rate"].as_u64().unwrap()).unwrap();
        for point in fixture["points"].as_array().unwrap() {
            let (f, db) = (point[0].as_f64().unwrap(), point[1].as_f64().unwrap());
            assert!((preset.response_db(f, rate) - db).abs() < 1e-6, "{f} Hz");
        }
        let preamp = fixture["effectivePreampDb"].as_f64().unwrap();
        assert!((preset.effective_preamp_db(rate) - preamp).abs() < 1e-6);
    }

    /// Writes `fixtures/sound/response.json`. Run once with `--ignored` after changing the maths.
    #[test]
    #[ignore = "writes the shared fixture"]
    fn write_response_fixture() {
        let preset = EqPreset {
            id: "user:fixture".into(),
            name: "Headphone correction".into(),
            preamp_db: -1.0,
            auto_headroom: true,
            graphic: false,
            bands: vec![
                band(BandKind::LowShelf, 105.0, 6.5, 0.7),
                band(BandKind::Peak, 180.0, -2.4, 1.1),
                band(BandKind::Peak, 3200.0, -2.6, 3.0),
                band(BandKind::HighShelf, 10_000.0, -1.5, 0.7),
            ],
        };
        let rate = 48_000;
        let effective = preset.effective_preamp_db(rate);
        let points: Vec<_> = [20.0, 50.0, 105.0, 180.0, 1000.0, 3200.0, 10_000.0, 19_000.0]
            .iter()
            .map(|f| serde_json::json!([f, preset.response_db(*f, rate)]))
            .collect();
        let json = serde_json::json!({
            "rate": rate,
            "preset": preset,
            "points": points,
            "effectivePreampDb": effective,
        });
        std::fs::write(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/sound/response.json"),
            serde_json::to_string_pretty(&json).unwrap() + "\n",
        )
        .unwrap();
    }
}
```

Add `pub mod sound;` to `crates/tonearm-core/src/lib.rs` after `pub mod signal_path;`.

Create `fixtures/sound/store.json`:

```json
{
  "presets": [
    {
      "id": "user:hp",
      "name": "Headphone correction",
      "preampDb": -6.1,
      "autoHeadroom": false,
      "graphic": false,
      "bands": [
        { "kind": "lowShelf", "freqHz": 105, "gainDb": 6.5, "q": 0.7 },
        { "kind": "peak", "freqHz": 3200, "gainDb": -2.6, "q": 3 },
        { "kind": "highShelf", "freqHz": 10000, "gainDb": -1.5, "q": 0.7 }
      ]
    }
  ],
  "outputs": {
    "hw:CARD=DAC": { "preset": "user:hp", "bypass": false, "crossfeed": "medium" },
    "pw:node:speakers": { "preset": "builtin:bass-boost", "bypass": false, "crossfeed": "off" },
    "bypassed": { "preset": "user:hp", "bypass": true, "crossfeed": "off" }
  },
  "crossfade": { "enabled": true, "seconds": 8 }
}
```

Create `fixtures/sound/response.json` with the content `{}` (Step 5 fills it).

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p tonearm-core sound`
Expected: FAIL to compile (`BandKind`, `EqPreset`, … not found).

- [ ] **Step 3: Write the implementation**

Put this above the test module in `crates/tonearm-core/src/sound.rs`:

```rust
//! Sound settings shared by the apps and the engine: EQ presets, crossfeed and crossfade, and
//! the filter maths both the engine and the editor's curve use (RBJ Audio EQ Cookbook biquads).

use std::collections::BTreeMap;
use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

/// Bands a preset can hold.
pub const MAX_BANDS: usize = 10;
/// Centre frequencies of the graphic EQ's bands.
pub const GRAPHIC_FREQS: [f64; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16_000.0,
];
/// Q of every graphic band.
pub const GRAPHIC_Q: f64 = 1.41;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BandKind {
    Peak,
    LowShelf,
    HighShelf,
}

/// One EQ band.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Band {
    pub kind: BandKind,
    pub freq_hz: f64,
    pub gain_db: f64,
    pub q: f64,
}

/// A named EQ.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EqPreset {
    /// `builtin:<name>` for starters, `user:<uuid>` for the user's own.
    pub id: String,
    pub name: String,
    pub preamp_db: f64,
    /// Lowers the preamp by the curve's largest boost, so boosts can't clip.
    pub auto_headroom: bool,
    /// Ten Peak bands at [`GRAPHIC_FREQS`], edited with sliders.
    #[serde(default)]
    pub graphic: bool,
    pub bands: Vec<Band>,
}

/// Bauer stereophonic-to-binaural crossfeed for headphones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Crossfeed {
    #[default]
    Off,
    Light,
    Medium,
    Strong,
}

impl Crossfeed {
    /// Cut-off in Hz and feed level in dB (the bs2b presets), or `None` when off.
    #[must_use]
    pub fn bs2b(self) -> Option<(f64, f64)> {
        match self {
            Self::Off => None,
            Self::Light => Some((700.0, 4.5)),
            Self::Medium => Some((700.0, 6.0)),
            Self::Strong => Some((650.0, 9.5)),
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Light => "Light",
            Self::Medium => "Medium",
            Self::Strong => "Strong",
        }
    }
}

/// What one output does to the sound.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputSound {
    /// Preset id, or `None` for no EQ.
    pub preset: Option<String>,
    #[serde(default)]
    pub bypass: bool,
    #[serde(default)]
    pub crossfeed: Crossfeed,
}

/// Fading from one track into the next. A playback setting, the same for every output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Crossfade {
    pub enabled: bool,
    pub seconds: u32,
}

impl Default for Crossfade {
    fn default() -> Self {
        Self {
            enabled: false,
            seconds: 6,
        }
    }
}

impl Crossfade {
    /// The fade length when crossfade is on.
    #[must_use]
    pub fn seconds_if_enabled(self) -> Option<u32> {
        self.enabled.then_some(self.seconds.clamp(1, 15))
    }
}

/// Everything the app stores in `sound.json`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundStore {
    /// The user's own presets; built-ins come from [`builtin_presets`].
    #[serde(default)]
    pub presets: Vec<EqPreset>,
    /// Keyed by output id.
    #[serde(default)]
    pub outputs: BTreeMap<String, OutputSound>,
    #[serde(default)]
    pub crossfade: Crossfade,
}

/// What the engine applies for the current output.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SoundSettings {
    pub eq: Option<EqPreset>,
    pub crossfeed: Crossfeed,
}

/// Normalised biquad coefficients (`a0` = 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coefficients {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Coefficients {
    /// Gain in dB at `freq`.
    #[must_use]
    pub fn magnitude_db(&self, freq: f64, rate: u32) -> f64 {
        let w = 2.0 * PI * freq / f64::from(rate.max(1));
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).log10()
    }
}

fn finite_or(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}

impl Band {
    /// The band within the supported ranges.
    #[must_use]
    pub fn clamped(self) -> Self {
        Self {
            kind: self.kind,
            freq_hz: finite_or(self.freq_hz, 1000.0).clamp(20.0, 20_000.0),
            gain_db: finite_or(self.gain_db, 0.0).clamp(-24.0, 24.0),
            q: finite_or(self.q, 0.71).clamp(0.1, 10.0),
        }
    }

    /// RBJ cookbook coefficients at `rate`. Shelves use Q for their slope.
    #[must_use]
    #[allow(clippy::many_single_char_names, clippy::similar_names)]
    pub fn coefficients(&self, rate: u32) -> Coefficients {
        let fs = f64::from(rate.max(1));
        let f0 = self.freq_hz.min(fs * 0.49);
        let a = 10f64.powf(self.gain_db / 40.0);
        let w0 = 2.0 * PI * f0 / fs;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * self.q);
        let s = 2.0 * a.sqrt() * alpha;
        let (b0, b1, b2, a0, a1, a2) = match self.kind {
            BandKind::Peak => (
                1.0 + alpha * a,
                -2.0 * cos,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos,
                1.0 - alpha / a,
            ),
            BandKind::LowShelf => (
                a * ((a + 1.0) - (a - 1.0) * cos + s),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                a * ((a + 1.0) - (a - 1.0) * cos - s),
                (a + 1.0) + (a - 1.0) * cos + s,
                -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                (a + 1.0) + (a - 1.0) * cos - s,
            ),
            BandKind::HighShelf => (
                a * ((a + 1.0) + (a - 1.0) * cos + s),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                a * ((a + 1.0) + (a - 1.0) * cos - s),
                (a + 1.0) - (a - 1.0) * cos + s,
                2.0 * ((a - 1.0) - (a + 1.0) * cos),
                (a + 1.0) - (a - 1.0) * cos - s,
            ),
        };
        Coefficients {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }
}

impl EqPreset {
    /// Clamps every value into range and drops bands past [`MAX_BANDS`].
    pub fn validate(&mut self) {
        self.bands.truncate(MAX_BANDS);
        for b in &mut self.bands {
            *b = b.clamped();
        }
        self.preamp_db = finite_or(self.preamp_db, 0.0).clamp(-24.0, 24.0);
    }

    /// The bands' combined gain at `freq`, without the preamp.
    #[must_use]
    pub fn response_db(&self, freq: f64, rate: u32) -> f64 {
        self.bands
            .iter()
            .map(|b| b.coefficients(rate).magnitude_db(freq, rate))
            .sum()
    }

    /// The preamp actually applied: with auto headroom, lowered by the largest boost on a
    /// 1/12-octave grid from 20 Hz to 20 kHz (below Nyquist).
    #[must_use]
    pub fn effective_preamp_db(&self, rate: u32) -> f64 {
        if !self.auto_headroom {
            return self.preamp_db;
        }
        let nyquist = f64::from(rate) / 2.0;
        let mut peak = 0.0_f64;
        for k in 0..=120_u32 {
            let f = (20.0 * 2f64.powf(f64::from(k) / 12.0)).min(20_000.0);
            if f >= nyquist {
                break;
            }
            peak = peak.max(self.response_db(f, rate));
        }
        self.preamp_db - peak
    }

    /// True when the preset leaves samples as they are.
    #[must_use]
    pub fn is_flat(&self, rate: u32) -> bool {
        self.bands.iter().all(|b| b.gain_db.abs() < 1e-9)
            && self.effective_preamp_db(rate).abs() < 1e-9
    }
}

impl SoundStore {
    /// Clamps every value into range.
    pub fn validate(&mut self) {
        for p in &mut self.presets {
            p.validate();
        }
        self.crossfade.seconds = self.crossfade.seconds.clamp(1, 15);
    }

    /// Finds a built-in or user preset.
    #[must_use]
    pub fn preset(&self, id: &str) -> Option<EqPreset> {
        builtin_presets()
            .into_iter()
            .chain(self.presets.iter().cloned())
            .find(|p| p.id == id)
    }

    /// What to apply for `output`. Unknown outputs get no EQ and no crossfeed.
    #[must_use]
    pub fn resolve(&self, output: &str) -> SoundSettings {
        let Some(o) = self.outputs.get(output) else {
            return SoundSettings::default();
        };
        let eq = if o.bypass {
            None
        } else {
            o.preset.as_deref().and_then(|id| self.preset(id))
        };
        SoundSettings {
            eq,
            crossfeed: o.crossfeed,
        }
    }
}

/// Read-only starter presets. All are graphic, so phones can edit copies directly.
#[must_use]
pub fn builtin_presets() -> Vec<EqPreset> {
    let graphic = |id: &str, name: &str, gains: [f64; 10]| EqPreset {
        id: format!("builtin:{id}"),
        name: name.into(),
        preamp_db: 0.0,
        auto_headroom: true,
        graphic: true,
        bands: GRAPHIC_FREQS
            .iter()
            .zip(gains)
            .map(|(&freq_hz, gain_db)| Band {
                kind: BandKind::Peak,
                freq_hz,
                gain_db,
                q: GRAPHIC_Q,
            })
            .collect(),
    };
    vec![
        graphic("flat", "Flat", [0.0; 10]),
        graphic("bass-boost", "Bass boost", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        graphic("treble-boost", "Treble boost", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0]),
        graphic("loudness", "Loudness", [6.0, 5.0, 3.0, 1.0, 0.0, 0.0, 0.0, 1.0, 3.0, 4.0]),
        graphic("vocal", "Vocal", [-2.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 2.0, 0.0, -1.0]),
    ]
}
```

- [ ] **Step 4: Run the tests (all but the fixture test pass)**

Run: `cargo test -p tonearm-core sound`
Expected: `response_matches_the_shared_fixture` FAILS (fixture is `{}`); the others PASS.

- [ ] **Step 5: Generate the fixture and rerun**

Run: `cargo test -p tonearm-core sound::tests::write_response_fixture -- --ignored`
Then: `cargo test -p tonearm-core sound`
Expected: all PASS. Open `fixtures/sound/response.json` and check that the 105 Hz point is about
+3 dB (half the shelf) and the 1 kHz point is near 0.

- [ ] **Step 6: Lint and commit**

Run: `cargo fmt --all && cargo clippy -p tonearm-core --all-targets -- -D warnings`

```bash
git add crates/tonearm-core/src/sound.rs crates/tonearm-core/src/lib.rs fixtures/sound
git commit -m "feat(core): sound settings model and EQ filter maths

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: Share float conversion and dither in the engine

A refactor with no change in behaviour: the chain and the crossfade need the converter's
`to_f64` and TPDF quantizer, and the chain needs the converter's float output before it is
quantized.

**Files:**
- Modify: `crates/tonearm-engine/src/process.rs`

**Interfaces:**
- Produces:
  - `pub(crate) fn to_f64(block: &Block, bit_depth: u8, out: &mut Vec<f64>)`
  - `pub(crate) struct Quantizer` with `new(to: AudioFormat)`, `quantize(&mut self, &[f64]) -> Block`,
    `clipped(&self) -> bool`, `reset_clipped(&mut self)`
  - `Converter::process_f64(&mut self, block: &Block, out: &mut Vec<f64>)`,
    `Converter::flush_f64(&mut self, out: &mut Vec<f64>)`

- [ ] **Step 1: Write the failing test**

Add to the existing `#[cfg(test)] mod tests` in `process.rs` (create the module with
`use super::*;` if there is none):

```rust
#[test]
fn float_output_equals_the_quantized_block() {
    use tonearm_core::signal_path::SampleEncoding;
    let from = AudioFormat { sample_rate: 44_100, bit_depth: 24, channels: 2, encoding: SampleEncoding::PcmInt };
    let to = AudioFormat { sample_rate: 48_000, bit_depth: 16, ..from };
    let block = Block::Int(crate::testing::signal(4096, 2, 24, 7));
    let mut a = Converter::new(from, to).unwrap();
    let mut b = Converter::new(from, to).unwrap();
    let quantized = a.process(&block);
    let mut floats = Vec::new();
    b.process_f64(&block, &mut floats);
    assert_eq!(floats.len(), quantized.len());
    let mut q = Quantizer::new(to);
    assert_eq!(q.quantize(&floats), quantized);
    assert!(!q.clipped());
    assert!(q.quantize(&[1.5, 0.0]).len() == 2 && q.clipped());
}
```

- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p tonearm-engine float_output_equals_the_quantized_block`
Expected: FAIL to compile (`process_f64`, `Quantizer` not found).

- [ ] **Step 3: Refactor**

In `process.rs`:

1. Replace the method `fn to_f64(&self, block: &Block, out: &mut Vec<f64>)` with a free function
   (same body, `self.from.bit_depth` → `bit_depth`):

```rust
/// Samples as `f64` in -1.0..1.0, appended to `out`.
pub(crate) fn to_f64(block: &Block, bit_depth: u8, out: &mut Vec<f64>) {
    match block {
        Block::Int(s) => {
            let scale = if bit_depth >= 32 {
                2_147_483_648.0
            } else {
                f64::from(1u32 << (bit_depth.clamp(1, 32) - 1).min(31))
            };
            out.extend(s.iter().map(|v| f64::from(*v) / scale));
        }
        Block::Float(s) => out.extend(s.iter().map(|v| f64::from(*v))),
    }
}
```

2. Move `tpdf` and `quantize` out of `Converter` into a new type, unchanged except that
   `quantize` records clipping:

```rust
/// Turns `f64` samples into an output format: TPDF dither of ±1 LSB for integers.
#[derive(Debug, Clone)]
pub(crate) struct Quantizer {
    to: AudioFormat,
    dither: u64,
    clipped: bool,
}

impl Quantizer {
    pub(crate) fn new(to: AudioFormat) -> Self {
        Self { to, dither: 0x9E37_79B9_7F4A_7C15, clipped: false }
    }

    /// True once a sample went past full scale.
    pub(crate) fn clipped(&self) -> bool {
        self.clipped
    }

    pub(crate) fn reset_clipped(&mut self) {
        self.clipped = false;
    }

    /// Triangular dither of ±1 LSB.
    fn tpdf(&mut self) -> f64 {
        // (body of the old Converter::tpdf, unchanged)
    }

    #[allow(clippy::cast_possible_truncation)]
    pub(crate) fn quantize(&mut self, samples: &[f64]) -> Block {
        if samples.iter().any(|v| v.abs() > 1.0) {
            self.clipped = true;
        }
        // (body of the old Converter::quantize, unchanged)
    }
}
```

3. In `Converter`: replace the field `dither: u64` with `quantizer: Quantizer`, and in `new`
   replace `dither: 0x9E37_79B9_7F4A_7C15,` with `quantizer: Quantizer::new(to),`.

4. Change `run` to append its float output to a caller's buffer instead of quantizing:
   - signature: `fn run(&mut self, mut input: Vec<f64>, last: bool, out: &mut Vec<f64>)`
   - delete its first two lines (`let mut out = std::mem::take(&mut self.out);` and
     `out.clear();`)
   - the no-resampler branch becomes:

```rust
        let Some(resampler) = self.resampler.as_mut() else {
            self.frames_out += (input.len() / self.channels) as u64;
            out.extend_from_slice(&input);
            input.clear();
            self.pending = input;
            return;
        };
```

   - delete its last three lines (`let block = self.quantize(&out);`, `self.out = out;`,
     `block`); it ends with `self.pending = input;`.

5. Replace `process` and `flush` with:

```rust
    /// Converts one block. The output may be shorter or longer than the
    /// input while the resampler fills; [`Converter::flush`] returns the rest.
    pub fn process(&mut self, block: &Block) -> Block {
        let mut out = std::mem::take(&mut self.out);
        out.clear();
        self.process_f64(block, &mut out);
        let block = self.quantizer.quantize(&out);
        self.out = out;
        block
    }

    /// Like [`Converter::process`], but appends unquantized samples to `out`.
    pub fn process_f64(&mut self, block: &Block, out: &mut Vec<f64>) {
        let mut input = std::mem::take(&mut self.pending);
        to_f64(block, self.from.bit_depth, &mut input);
        self.frames_in += (block.len() / self.channels) as u64;
        self.run(input, false, out);
    }

    /// Returns what is still buffered at the end of the stream.
    pub fn flush(&mut self) -> Block {
        let mut out = std::mem::take(&mut self.out);
        out.clear();
        self.flush_f64(&mut out);
        let block = self.quantizer.quantize(&out);
        self.out = out;
        block
    }

    /// Like [`Converter::flush`], but appends unquantized samples to `out`.
    pub fn flush_f64(&mut self, out: &mut Vec<f64>) {
        let input = std::mem::take(&mut self.pending);
        self.run(input, true, out);
    }
```

- [ ] **Step 4: Run the engine tests**

Run: `cargo test -p tonearm-engine`
Expected: all PASS, including the existing golden and resampler tests (behaviour unchanged).

- [ ] **Step 5: Lint and commit**

Run: `cargo fmt --all && cargo clippy -p tonearm-engine --all-targets -- -D warnings`

```bash
git add crates/tonearm-engine/src/process.rs
git commit -m "refactor(engine): share float conversion and dither outside the converter

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: EQ and crossfeed filters

**Files:**
- Create: `crates/tonearm-engine/src/sound/mod.rs`, `sound/eq.rs`, `sound/crossfeed.rs`
- Modify: `crates/tonearm-engine/src/lib.rs`

**Interfaces:**
- Consumes: `EqPreset`, `Coefficients`, `Band::coefficients` (Task 1).
- Produces:
  - `sound::eq::Eq` with `new(&EqPreset, rate: u32, channels: usize)`,
    `update(&mut self, &EqPreset, rate: u32)`, `preamp_db() -> f64`, `process(&mut self, &mut [f64])`
  - `sound::crossfeed::Bs2b` with `new(fcut: f64, feed_db: f64, rate: u32)`,
    `set(&mut self, fcut, feed_db, rate)`, `process(&mut self, &mut [f64])` (interleaved stereo)

- [ ] **Step 1: Write the failing tests**

`crates/tonearm-engine/src/sound/mod.rs`:

```rust
//! Sound processing: EQ, crossfeed and crossfade. Nothing here runs while it is switched off.

pub mod crossfeed;
pub mod eq;
```

Add `pub mod sound;` to `crates/tonearm-engine/src/lib.rs` after `pub mod report;`.

`crates/tonearm-engine/src/sound/eq.rs`, tests only:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_core::sound::{Band, BandKind};

    fn sine(freq: f64, rate: u32, frames: usize) -> Vec<f64> {
        (0..frames)
            .map(|i| 0.25 * (2.0 * std::f64::consts::PI * freq * i as f64 / f64::from(rate)).sin())
            .collect()
    }

    fn rms(s: &[f64]) -> f64 {
        (s.iter().map(|v| v * v).sum::<f64>() / s.len() as f64).sqrt()
    }

    fn preset(kind: BandKind, freq_hz: f64, gain_db: f64, q: f64) -> EqPreset {
        EqPreset {
            id: "t".into(),
            name: "T".into(),
            preamp_db: 0.0,
            auto_headroom: false,
            graphic: false,
            bands: vec![Band { kind, freq_hz, gain_db, q }],
        }
    }

    #[test]
    fn measured_gain_matches_the_analytic_response() {
        let rate = 48_000;
        for (kind, f0, gain, q) in [
            (BandKind::Peak, 1000.0, 6.0, 1.0),
            (BandKind::LowShelf, 150.0, -5.0, 0.707),
            (BandKind::HighShelf, 6000.0, 4.0, 0.707),
        ] {
            let p = preset(kind, f0, gain, q);
            for test_freq in [60.0, 150.0, 1000.0, 6000.0, 15_000.0] {
                let input = sine(test_freq, rate, 48_000);
                let mut out = input.clone();
                Eq::new(&p, rate, 1).process(&mut out);
                // Skip the first half: the filter's start-up transient.
                let measured = 20.0 * (rms(&out[24_000..]) / rms(&input[24_000..])).log10();
                let expected = p.response_db(test_freq, rate);
                assert!((measured - expected).abs() < 0.1, "{kind:?} at {test_freq} Hz");
            }
        }
    }

    #[test]
    fn preamp_scales_and_channels_are_independent() {
        let mut p = preset(BandKind::Peak, 1000.0, 0.0, 1.0);
        p.preamp_db = -6.0;
        let mut eq = Eq::new(&p, 48_000, 2);
        let mut buf = vec![0.5, -0.25, 0.5, -0.25];
        eq.process(&mut buf);
        let g = 10f64.powf(-6.0 / 20.0);
        for (out, input) in buf.iter().zip([0.5, -0.25, 0.5, -0.25]) {
            assert!((out - input * g).abs() < 1e-12);
        }
    }

    #[test]
    fn updating_keeps_the_filter_memory() {
        let p = preset(BandKind::Peak, 500.0, 6.0, 1.0);
        let input = sine(440.0, 48_000, 4800);
        let mut whole = input.clone();
        Eq::new(&p, 48_000, 1).process(&mut whole);
        let mut split = input;
        let mut eq = Eq::new(&p, 48_000, 1);
        eq.process(&mut split[..2400]);
        eq.update(&p, 48_000);
        eq.process(&mut split[2400..]);
        assert_eq!(whole, split);
    }
}
```

`crates/tonearm-engine/src/sound/crossfeed.rs`, tests only:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_core::sound::Crossfeed;

    fn settle(x: &mut Bs2b, l: f64, r: f64) -> (f64, f64) {
        let mut buf = vec![0.0; 96_000 * 2];
        for f in buf.chunks_exact_mut(2) {
            f[0] = l;
            f[1] = r;
        }
        x.process(&mut buf);
        (buf[buf.len() - 2], buf[buf.len() - 1])
    }

    #[test]
    fn low_frequencies_feed_across_at_the_preset_level() {
        for level in [Crossfeed::Light, Crossfeed::Medium, Crossfeed::Strong] {
            let (fc, feed) = level.bs2b().unwrap();
            let mut x = Bs2b::new(fc, feed, 48_000);
            let (l, r) = settle(&mut x, 0.5, 0.0);
            assert!((20.0 * (r / l).log10() + feed).abs() < 0.05, "{level:?}");
        }
    }

    #[test]
    fn mono_passes_at_unity() {
        let (fc, feed) = Crossfeed::Medium.bs2b().unwrap();
        let mut x = Bs2b::new(fc, feed, 44_100);
        let (l, r) = settle(&mut x, 0.5, 0.5);
        assert!((l - 0.5).abs() < 1e-6 && (r - 0.5).abs() < 1e-6);
    }

    #[test]
    fn high_frequencies_stay_mostly_on_their_side() {
        let (fc, feed) = Crossfeed::Strong.bs2b().unwrap();
        let mut x = Bs2b::new(fc, feed, 48_000);
        let mut buf: Vec<f64> = (0..48_000)
            .flat_map(|i| {
                let v = 0.5 * (2.0 * std::f64::consts::PI * 10_000.0 * f64::from(i) / 48_000.0).sin();
                [v, 0.0]
            })
            .collect();
        x.process(&mut buf);
        let power = |c: usize| buf[48_000..].iter().skip(c).step_by(2).map(|v| v * v).sum::<f64>();
        let ratio_db = 10.0 * (power(1) / power(0)).log10();
        assert!(ratio_db < -(feed + 15.0), "{ratio_db}");
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p tonearm-engine sound::`
Expected: FAIL to compile (`Eq`, `Bs2b` not found).

- [ ] **Step 3: Write the implementations**

Above the tests in `sound/eq.rs`:

```rust
//! The EQ: a preamp and a cascade of biquads per channel, in 64-bit float (transposed direct
//! form II).

use tonearm_core::sound::{Coefficients, EqPreset};

#[derive(Debug, Clone)]
pub struct Eq {
    channels: usize,
    preamp_db: f64,
    gain: f64,
    coeffs: Vec<Coefficients>,
    /// `[z1, z2]` per band and channel, band-major.
    state: Vec<[f64; 2]>,
}

impl Eq {
    #[must_use]
    pub fn new(preset: &EqPreset, rate: u32, channels: usize) -> Self {
        let mut eq = Self {
            channels: channels.max(1),
            preamp_db: 0.0,
            gain: 1.0,
            coeffs: Vec::new(),
            state: Vec::new(),
        };
        eq.update(preset, rate);
        eq
    }

    /// New settings. The filter memory is kept while the band count stays the same, so moving
    /// a slider doesn't click.
    pub fn update(&mut self, preset: &EqPreset, rate: u32) {
        self.preamp_db = preset.effective_preamp_db(rate);
        self.gain = 10f64.powf(self.preamp_db / 20.0);
        let coeffs: Vec<_> = preset.bands.iter().map(|b| b.coefficients(rate)).collect();
        if coeffs.len() != self.coeffs.len() {
            self.state = vec![[0.0; 2]; coeffs.len() * self.channels];
        }
        self.coeffs = coeffs;
    }

    /// The preamp applied, after auto headroom.
    #[must_use]
    pub fn preamp_db(&self) -> f64 {
        self.preamp_db
    }

    /// Filters interleaved samples in place.
    pub fn process(&mut self, buf: &mut [f64]) {
        let ch = self.channels;
        for (i, x) in buf.iter_mut().enumerate() {
            let c = i % ch;
            let mut v = *x * self.gain;
            for (b, k) in self.coeffs.iter().enumerate() {
                let z = &mut self.state[b * ch + c];
                let y = k.b0 * v + z[0];
                z[0] = k.b1 * v - k.a1 * y + z[1];
                z[1] = k.b2 * v - k.a2 * y;
                v = y;
            }
            *x = v;
        }
    }
}
```

Above the tests in `sound/crossfeed.rs`:

```rust
//! Bauer stereophonic-to-binaural crossfeed (after libbs2b by Boris Mikhaylov): each channel
//! gets a low-passed copy of the other, and a matching high boost keeps the overall tone, so
//! mono stays at unity.

use std::f64::consts::PI;

#[derive(Debug, Clone, Default)]
pub struct Bs2b {
    a0_lo: f64,
    b1_lo: f64,
    a0_hi: f64,
    a1_hi: f64,
    b1_hi: f64,
    gain: f64,
    lo: [f64; 2],
    hi: [f64; 2],
    asis: [f64; 2],
}

impl Bs2b {
    #[must_use]
    pub fn new(fcut: f64, feed_db: f64, rate: u32) -> Self {
        let mut x = Self::default();
        x.set(fcut, feed_db, rate);
        x
    }

    /// New settings; the filter memory is kept.
    pub fn set(&mut self, fcut: f64, feed_db: f64, rate: u32) {
        let fs = f64::from(rate.max(1));
        let gb_lo = feed_db * -5.0 / 6.0 - 3.0;
        let gb_hi = feed_db / 6.0 - 3.0;
        let g_lo = 10f64.powf(gb_lo / 20.0);
        let g_hi = 1.0 - 10f64.powf(gb_hi / 20.0);
        let fc_hi = fcut * 2f64.powf((gb_lo - 20.0 * g_hi.log10()) / 12.0);
        let x = (-2.0 * PI * fcut / fs).exp();
        self.b1_lo = x;
        self.a0_lo = g_lo * (1.0 - x);
        let x = (-2.0 * PI * fc_hi / fs).exp();
        self.b1_hi = x;
        self.a0_hi = 1.0 - g_hi * (1.0 - x);
        self.a1_hi = -x;
        self.gain = 1.0 / (1.0 - g_hi + g_lo);
    }

    /// Processes interleaved stereo in place.
    pub fn process(&mut self, buf: &mut [f64]) {
        for f in buf.chunks_exact_mut(2) {
            let (l, r) = (f[0], f[1]);
            self.lo[0] = self.a0_lo * l + self.b1_lo * self.lo[0];
            self.lo[1] = self.a0_lo * r + self.b1_lo * self.lo[1];
            self.hi[0] = self.a0_hi * l + self.a1_hi * self.asis[0] + self.b1_hi * self.hi[0];
            self.hi[1] = self.a0_hi * r + self.a1_hi * self.asis[1] + self.b1_hi * self.hi[1];
            self.asis = [l, r];
            f[0] = (self.hi[0] + self.lo[1]) * self.gain;
            f[1] = (self.hi[1] + self.lo[0]) * self.gain;
        }
    }
}
```

The test helpers use `as f64` on `usize`; add `#[allow(clippy::cast_precision_loss)]` on the
`tests` modules if clippy flags it.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p tonearm-engine sound::`
Expected: all PASS.

- [ ] **Step 5: Lint and commit**

Run: `cargo fmt --all && cargo clippy -p tonearm-engine --all-targets -- -D warnings`

```bash
git add crates/tonearm-engine/src/sound crates/tonearm-engine/src/lib.rs
git commit -m "feat(engine): EQ biquads and Bauer crossfeed

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 4: Sound chain in the output path

**Files:**
- Create: `crates/tonearm-engine/src/sound/chain.rs`
- Modify: `crates/tonearm-engine/src/sound/mod.rs`, `crates/tonearm-engine/src/player.rs`
- Create: `crates/tonearm-engine/tests/sound.rs`

**Interfaces:**
- Consumes: `Eq`, `Bs2b` (Task 3); `to_f64`, `Quantizer`, `Converter::process_f64`/`flush_f64`
  (Task 2); `SoundSettings`, `Crossfeed` (Task 1).
- Produces:
  - `sound::Chain` with `new(format: AudioFormat)`, `set(&mut self, &SoundSettings)`,
    `active() -> bool`, `process(&mut self, &mut [f64]) -> Block`, `describe() -> Vec<String>`,
    `take_report_change() -> bool`
  - `Command::SetSound(SoundSettings)` on the player

- [ ] **Step 1: Write the failing tests**

`crates/tonearm-engine/tests/sound.rs`:

```rust
//! EQ, crossfeed and crossfade through the player into `MemoryOutput`.

use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use tonearm_core::signal_path::{SignalPath, StageKind, StageStatus};
use tonearm_core::sound::{Band, BandKind, Crossfeed, EqPreset, SoundSettings, builtin_presets};
use tonearm_engine::testing::{signal, write_wav};
use tonearm_engine::{Command, Event, MemoryOutput, Player, TrackSpec};

fn until_ended(events: &Receiver<Event>) -> Vec<Event> {
    let mut seen = Vec::new();
    loop {
        let e = events.recv_timeout(Duration::from_secs(20)).expect("player stopped reporting");
        let end = e == Event::QueueEnded;
        seen.push(e);
        if end {
            return seen;
        }
    }
}

fn last_path(events: &[Event]) -> SignalPath {
    events
        .iter()
        .rev()
        .find_map(|e| match e {
            Event::SignalPath(p) => Some(p.clone()),
            _ => None,
        })
        .expect("a Signal Path")
}

fn play(path: &Path, settings: SoundSettings) -> (MemoryOutput, Vec<Event>) {
    let output = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(output.clone()));
    player.send(Command::SetSound(settings));
    player.send(Command::Load {
        queue: vec![TrackSpec::file("a", path)],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    (output, seen)
}

fn eq(name: &str, gain_db: f64, auto_headroom: bool) -> EqPreset {
    EqPreset {
        id: "user:test".into(),
        name: name.into(),
        preamp_db: 0.0,
        auto_headroom,
        graphic: false,
        bands: vec![Band { kind: BandKind::Peak, freq_hz: 1000.0, gain_db, q: 1.0 }],
    }
}

#[test]
fn an_inactive_chain_leaves_every_sample_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.wav");
    let samples = signal(20_000, 2, 24, 11);
    write_wav(&path, 96_000, 24, 2, &samples);
    for settings in [
        SoundSettings::default(),
        SoundSettings { eq: Some(builtin_presets()[0].clone()), crossfeed: Crossfeed::Off },
    ] {
        let (output, events) = play(&path, settings);
        assert_eq!(output.log().int, samples);
        let report = last_path(&events);
        assert!(report.stages.iter().all(|s| s.kind != StageKind::Processing));
    }
}

#[test]
fn an_active_chain_is_reported_and_changes_the_samples() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.wav");
    let samples = signal(20_000, 2, 16, 12);
    write_wav(&path, 44_100, 16, 2, &samples);
    let (output, events) = play(
        &path,
        SoundSettings { eq: Some(eq("Presence", 4.0, true)), crossfeed: Crossfeed::Medium },
    );
    assert_ne!(output.log().int, samples);
    assert_eq!(output.log().int.len(), samples.len());
    let stage = last_path(&events)
        .stages
        .into_iter()
        .find(|s| s.kind == StageKind::Processing)
        .expect("a Processing stage");
    assert_eq!(stage.status, StageStatus::Modified);
    assert!(stage.summary.starts_with("EQ: Presence (1 band, −4.0 dB preamp)"), "{}", stage.summary);
    assert!(stage.summary.contains(" · Crossfeed: Medium · Dither to 16-bit"), "{}", stage.summary);
}

#[test]
fn clipping_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("loud.wav");
    let samples: Vec<i32> = (0..44_100 * 2)
        .map(|i| {
            let t = f64::from(i / 2) / 44_100.0;
            #[allow(clippy::cast_possible_truncation)]
            let v = (30_000.0 * (2.0 * std::f64::consts::PI * 1000.0 * t).sin()) as i32;
            v
        })
        .collect();
    write_wav(&path, 44_100, 16, 2, &samples);
    let (_, events) = play(&path, SoundSettings { eq: Some(eq("Hot", 12.0, false)), crossfeed: Crossfeed::Off });
    let summary = last_path(&events)
        .stages
        .into_iter()
        .find(|s| s.kind == StageKind::Processing)
        .unwrap()
        .summary;
    assert!(summary.ends_with(" · Clipped"), "{summary}");
}
```

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p tonearm-engine --test sound`
Expected: FAIL to compile (`Command::SetSound` not found).

- [ ] **Step 3: Write `Chain`**

`crates/tonearm-engine/src/sound/chain.rs`:

```rust
//! What runs between conversion and the device when EQ or crossfeed is on.

use tonearm_core::signal_path::{AudioFormat, SampleEncoding};
use tonearm_core::sound::{Crossfeed, SoundSettings};

use super::crossfeed::Bs2b;
use super::eq::Eq;
use crate::decode::Block;
use crate::process::Quantizer;

/// EQ, then crossfeed, then the device format with TPDF dither for integers.
#[derive(Debug, Clone)]
pub struct Chain {
    format: AudioFormat,
    eq: Option<Eq>,
    eq_label: String,
    crossfeed: Option<(Bs2b, Crossfeed)>,
    quantizer: Quantizer,
    reported_clip: bool,
}

/// `−6.1`, `+2.0`, `0.0`, with a true minus sign.
fn signed(v: f64) -> String {
    if v <= -0.05 {
        format!("−{:.1}", -v)
    } else if v >= 0.05 {
        format!("+{v:.1}")
    } else {
        "0.0".into()
    }
}

impl Chain {
    /// An inactive chain for a device format.
    #[must_use]
    pub fn new(format: AudioFormat) -> Self {
        Self {
            format,
            eq: None,
            eq_label: String::new(),
            crossfeed: None,
            quantizer: Quantizer::new(format),
            reported_clip: false,
        }
    }

    /// Applies new settings at the next block. DSD/DoP and flat presets stay inactive;
    /// crossfeed needs stereo.
    pub fn set(&mut self, settings: &SoundSettings) {
        let pcm = matches!(self.format.encoding, SampleEncoding::PcmInt | SampleEncoding::PcmFloat);
        let rate = self.format.sample_rate;
        let channels = usize::from(self.format.channels);
        match settings.eq.as_ref().filter(|p| pcm && !p.is_flat(rate)) {
            Some(p) => {
                let eq = match self.eq.take() {
                    Some(mut eq) => {
                        eq.update(p, rate);
                        eq
                    }
                    None => Eq::new(p, rate, channels),
                };
                let n = p.bands.len();
                self.eq_label = format!(
                    "EQ: {} ({n} {}, {} dB preamp)",
                    p.name,
                    if n == 1 { "band" } else { "bands" },
                    signed(eq.preamp_db()),
                );
                self.eq = Some(eq);
            }
            None => self.eq = None,
        }
        match settings.crossfeed.bs2b().filter(|_| pcm && channels == 2) {
            Some((fc, feed)) => match &mut self.crossfeed {
                Some((x, level)) => {
                    x.set(fc, feed, rate);
                    *level = settings.crossfeed;
                }
                None => self.crossfeed = Some((Bs2b::new(fc, feed, rate), settings.crossfeed)),
            },
            None => self.crossfeed = None,
        }
        self.quantizer.reset_clipped();
        self.reported_clip = false;
    }

    /// False when blocks should go to the device untouched.
    #[must_use]
    pub fn active(&self) -> bool {
        self.eq.is_some() || self.crossfeed.is_some()
    }

    /// Processes `f64` samples in place and returns them in the device format.
    pub fn process(&mut self, buf: &mut [f64]) -> Block {
        if let Some(eq) = &mut self.eq {
            eq.process(buf);
        }
        if let Some((x, _)) = &mut self.crossfeed {
            x.process(buf);
        }
        self.quantizer.quantize(buf)
    }

    /// The active steps for the Signal Path, in order.
    #[must_use]
    pub fn describe(&self) -> Vec<String> {
        let mut parts = Vec::new();
        if self.eq.is_some() {
            parts.push(self.eq_label.clone());
        }
        if let Some((_, level)) = &self.crossfeed {
            parts.push(format!("Crossfeed: {}", level.label()));
        }
        if self.active() && self.format.encoding == SampleEncoding::PcmInt {
            parts.push(format!("Dither to {}-bit", self.format.bit_depth));
        }
        if self.quantizer.clipped() {
            parts.push("Clipped".into());
        }
        parts
    }

    /// True once, when samples first clip after a settings change.
    pub fn take_report_change(&mut self) -> bool {
        if self.quantizer.clipped() && !self.reported_clip {
            self.reported_clip = true;
            return true;
        }
        false
    }
}
```

Add to `sound/mod.rs`:

```rust
pub mod chain;

pub use chain::Chain;
```

- [ ] **Step 4: Run the chain through `Sink`**

In `player.rs`:

1. Imports: add `use tonearm_core::signal_path::{Stage, StageKind, StageStatus};` and
   `use tonearm_core::sound::SoundSettings;` and `use crate::sound::Chain;`.

2. `Command`: add after `SetRepeat(Repeat),`:

```rust
    /// EQ and crossfeed for the current output. Applies at the next block.
    SetSound(SoundSettings),
```

3. `Sink`: add fields `chain: Chain,` and `scratch: Vec<f64>,` (doc: "Reused float buffer for
   the chain."). Replace `write` and `drain`:

```rust
impl Sink {
    fn write(&mut self, block: &Block, tap: &crate::analysis::Tap) -> tonearm_core::Result<()> {
        if self.chain.active() {
            let mut buf = std::mem::take(&mut self.scratch);
            buf.clear();
            match &mut self.converter {
                Some(c) => c.process_f64(block, &mut buf),
                None => crate::process::to_f64(block, self.source.bit_depth, &mut buf),
            }
            let result = self.emit(&mut buf, tap);
            self.scratch = buf;
            return result;
        }
        let converted;
        let samples = if let Some(converter) = &mut self.converter {
            converted = converter.process(block);
            if converted.is_empty() {
                return Ok(());
            }
            converted.samples()
        } else {
            block.samples()
        };
        self.session.write(samples)?;
        tap.push(samples, self.accepted);
        Ok(())
    }

    /// Runs float samples through the chain and writes them.
    fn emit(&mut self, buf: &mut [f64], tap: &crate::analysis::Tap) -> tonearm_core::Result<()> {
        if buf.is_empty() {
            return Ok(());
        }
        let out = self.chain.process(buf);
        self.session.write(out.samples())?;
        tap.push(out.samples(), self.accepted);
        Ok(())
    }
```

   Keep `flush` as it is. In `drain`, replace the converter branch:

```rust
    fn drain(&mut self, tap: &crate::analysis::Tap) -> tonearm_core::Result<()> {
        if self.chain.active() {
            if let Some(c) = self.converter.as_mut() {
                let mut buf = std::mem::take(&mut self.scratch);
                buf.clear();
                c.flush_f64(&mut buf);
                let result = self.emit(&mut buf, tap);
                self.scratch = buf;
                result?;
            }
        } else if let Some(c) = self.converter.as_mut() {
            let tail = c.flush();
            if !tail.is_empty() {
                self.session.write(tail.samples())?;
                tap.push(tail.samples(), self.accepted);
            }
        }
        self.session.drain()
    }
```

   (Keep whatever the existing `drain` does after the converter tail; only the converter part
   changes.)

4. `Engine`: add field `sound: SoundSettings,` (doc: "EQ and crossfeed for the current
   output.") and `sound: SoundSettings::default(),` in `new`.

5. `ensure_session`: build the chain with the sink:

```rust
        let mut chain = Chain::new(accepted);
        chain.set(&self.sound);
        self.sink = Some(Sink {
            source: format,
            accepted,
            session,
            converter,
            chain,
            scratch: Vec::new(),
            // reason: (unchanged)
```

6. `handle`: add before the `edit @ (...)` arm:

```rust
            Command::SetSound(settings) => {
                self.sound = settings;
                if let Some(k) = self.sink.as_mut() {
                    k.chain.set(&self.sound);
                }
                self.report();
            }
```

7. `report`: replace `let processing = k.converter.as_ref().map(|c| c.stage(&k.reason));` with
   `let processing = processing_stage(k, false);` and add the free function:

```rust
/// The Processing stage: conversion, the sound chain and a running crossfade, or `None` when
/// samples pass through untouched.
fn processing_stage(k: &Sink, fading: bool) -> Option<Stage> {
    let mut parts = k.chain.describe();
    if fading {
        parts.push("Crossfade".into());
    }
    let converted = k.converter.as_ref().map(|c| c.stage(&k.reason));
    if parts.is_empty() {
        return converted;
    }
    let extra = parts.join(" · ");
    Some(match converted {
        Some(mut stage) => {
            stage.summary = format!("{} · {extra}", stage.summary);
            stage
        }
        None => {
            let mut stage = Stage::new(StageKind::Processing, StageStatus::Modified, extra);
            stage.input = Some(k.source);
            stage.output = Some(k.accepted);
            stage
        }
    })
}
```

8. `pump`: after the existing `take_report_change` check on the session, also report when the
   chain first clips:

```rust
                if self.sink.as_mut().is_some_and(|k| {
                    let session = k.session.take_report_change();
                    k.chain.take_report_change() || session
                }) {
                    self.report();
                }
```

   (This replaces the existing `if self.sink.as_mut().is_some_and(|k| k.session.take_report_change())`
   block.)

- [ ] **Step 5: Run the tests**

Run: `cargo test -p tonearm-engine`
Expected: all PASS, including `tests/sound.rs` and the existing golden tests.

- [ ] **Step 6: Lint and commit**

Run: `cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings`

```bash
git add crates/tonearm-engine
git commit -m "feat(engine): EQ and crossfeed chain in the output path

Untouched samples when the chain is inactive; the Processing stage lists
each active step, dither and clipping.

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: Crossfade

**Files:**
- Create: `crates/tonearm-engine/src/sound/fade.rs`
- Modify: `crates/tonearm-engine/src/sound/mod.rs`, `crates/tonearm-engine/src/player.rs`,
  `crates/tonearm-engine/tests/golden.rs`, `crates/tonearm-engine/tests/sound.rs`,
  `apps/tonearm-app/src-tauri/src/device/tests.rs`, `apps/tonearm-app/src-tauri/src/server.rs`,
  `apps/tonearm-app/src-tauri/src/playback.rs` (add `album_id: None` to literals only)

**Interfaces:**
- Consumes: `to_f64`, `Quantizer` (Task 2); `processing_stage` (Task 4).
- Produces:
  - `TrackSpec.album_id: Option<String>`
  - `Command::SetCrossfade(Option<u32>)` (seconds; `None` is off)
  - `sound::fade::{FadeCheck, fade_frames, FadeMix}`

- [ ] **Step 1: Write the failing unit tests**

`crates/tonearm-engine/src/sound/fade.rs`, tests only:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_core::signal_path::SampleEncoding;

    const CD: AudioFormat = AudioFormat {
        sample_rate: 44_100,
        bit_depth: 16,
        channels: 2,
        encoding: SampleEncoding::PcmInt,
    };

    fn check() -> FadeCheck<'static> {
        FadeCheck {
            seconds: Some(5),
            repeat_one: false,
            albums: (Some("1"), Some("2")),
            formats: (CD, CD),
            lengths: (Some(44_100 * 60), Some(44_100 * 60)),
        }
    }

    #[test]
    fn fades_between_different_albums_in_the_same_format() {
        assert_eq!(fade_frames(&check()), Some(44_100 * 5));
        assert_eq!(fade_frames(&FadeCheck { albums: (None, None), ..check() }), Some(44_100 * 5));
    }

    #[test]
    fn never_fades_where_the_spec_says_not_to() {
        let hi = AudioFormat { sample_rate: 96_000, ..CD };
        let deep = AudioFormat { bit_depth: 24, ..CD };
        let dsd = AudioFormat { encoding: SampleEncoding::Dop, ..CD };
        for c in [
            FadeCheck { seconds: None, ..check() },
            FadeCheck { repeat_one: true, ..check() },
            FadeCheck { albums: (Some("1"), Some("1")), ..check() },
            FadeCheck { formats: (CD, hi), ..check() },
            FadeCheck { formats: (CD, deep), ..check() },
            FadeCheck { formats: (dsd, dsd), ..check() },
            FadeCheck { lengths: (Some(44_100 * 9), Some(44_100 * 60)), ..check() },
            FadeCheck { lengths: (Some(44_100 * 60), None), ..check() },
        ] {
            assert_eq!(fade_frames(&c), None, "{c:?}");
        }
    }

    #[test]
    fn the_mix_is_equal_power() {
        let fmt = AudioFormat { encoding: SampleEncoding::PcmFloat, bit_depth: 32, channels: 1, ..CD };
        let mut mix = FadeMix::new(fmt, 4);
        assert!(mix.wants_outgoing(4));
        mix.push_outgoing(&Block::Float(vec![1.0; 4]));
        assert!(!mix.wants_outgoing(4));
        let out = mix.mix(&Block::Float(vec![1.0; 4]));
        let Block::Float(out) = out else { panic!("float in, float out") };
        let half = std::f32::consts::FRAC_PI_4;
        assert!((out[0] - 1.0).abs() < 1e-6);
        assert!((out[2] - (half.cos() + half.sin())).abs() < 1e-6);
        assert!(mix.finished());
    }

    #[test]
    fn a_short_outgoing_track_fades_in_against_silence() {
        let fmt = AudioFormat { encoding: SampleEncoding::PcmFloat, bit_depth: 32, channels: 1, ..CD };
        let mut mix = FadeMix::new(fmt, 4);
        mix.outgoing_ended();
        assert!(!mix.wants_outgoing(4));
        let Block::Float(out) = mix.mix(&Block::Float(vec![1.0; 2])) else { panic!() };
        assert!(out[0].abs() < 1e-6);
        assert!(!mix.finished());
    }
}
```

Add `pub mod fade;` to `sound/mod.rs`.

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p tonearm-engine sound::fade`
Expected: FAIL to compile.

- [ ] **Step 3: Write `fade.rs`**

Above the tests:

```rust
//! Crossfade: when to fade, and the equal-power mix of the outgoing and incoming track. Both
//! tracks share one format, so the mix happens before conversion and the sound chain.

use std::collections::VecDeque;
use std::f64::consts::FRAC_PI_2;

use tonearm_core::signal_path::{AudioFormat, SampleEncoding};

use crate::decode::Block;
use crate::process::{Quantizer, to_f64};

/// What decides whether two tracks fade into each other.
#[derive(Debug, Clone, Copy)]
pub struct FadeCheck<'a> {
    /// Fade length, or `None` when crossfade is off.
    pub seconds: Option<u32>,
    pub repeat_one: bool,
    /// Album ids of the outgoing and incoming track.
    pub albums: (Option<&'a str>, Option<&'a str>),
    pub formats: (AudioFormat, AudioFormat),
    /// Track lengths in frames, when known.
    pub lengths: (Option<u64>, Option<u64>),
}

/// The fade length in frames, or `None` when these tracks change over without a fade.
#[must_use]
pub fn fade_frames(c: &FadeCheck<'_>) -> Option<u64> {
    let seconds = c.seconds?;
    let (a, b) = c.formats;
    let pcm = matches!(a.encoding, SampleEncoding::PcmInt | SampleEncoding::PcmFloat);
    let same_album = matches!(c.albums, (Some(x), Some(y)) if x == y);
    if c.repeat_one || !pcm || a != b || same_album {
        return None;
    }
    let frames = u64::from(seconds) * u64::from(a.sample_rate);
    let (Some(out_len), Some(in_len)) = c.lengths else {
        return None;
    };
    (out_len >= 2 * frames && in_len >= 2 * frames).then_some(frames)
}

/// Mixes the end of one track into the start of the next with cos/sin gains.
#[derive(Debug)]
pub struct FadeMix {
    format: AudioFormat,
    channels: usize,
    total: u64,
    done: u64,
    outgoing: VecDeque<f64>,
    ended: bool,
    quantizer: Quantizer,
    scratch: Vec<f64>,
}

impl FadeMix {
    /// A fade over `total` frames of `format`.
    #[must_use]
    pub fn new(format: AudioFormat, total: u64) -> Self {
        Self {
            format,
            channels: usize::from(format.channels.max(1)),
            total: total.max(1),
            done: 0,
            outgoing: VecDeque::new(),
            ended: false,
            quantizer: Quantizer::new(format),
            scratch: Vec::new(),
        }
    }

    /// True while fewer than `frames` outgoing frames are buffered and more can come.
    #[must_use]
    pub fn wants_outgoing(&self, frames: usize) -> bool {
        !self.ended && self.outgoing.len() < frames * self.channels
    }

    pub fn push_outgoing(&mut self, block: &Block) {
        self.scratch.clear();
        to_f64(block, self.format.bit_depth, &mut self.scratch);
        self.outgoing.extend(self.scratch.iter().copied());
    }

    /// The outgoing track has no more samples; the rest of the fade mixes against silence.
    pub fn outgoing_ended(&mut self) {
        self.ended = true;
    }

    /// Mixes one incoming block with the same number of outgoing frames.
    #[allow(clippy::cast_precision_loss)]
    pub fn mix(&mut self, incoming: &Block) -> Block {
        self.scratch.clear();
        to_f64(incoming, self.format.bit_depth, &mut self.scratch);
        for (i, v) in self.scratch.iter_mut().enumerate() {
            let frame = self.done + (i / self.channels) as u64;
            let p = (frame as f64 / self.total as f64).min(1.0) * FRAC_PI_2;
            let out = self.outgoing.pop_front().unwrap_or(0.0);
            *v = *v * p.sin() + out * p.cos();
        }
        self.done += (self.scratch.len() / self.channels) as u64;
        self.quantizer.quantize(&self.scratch)
    }

    /// True once the fade has run its full length.
    #[must_use]
    pub fn finished(&self) -> bool {
        self.done >= self.total
    }
}
```

- [ ] **Step 4: Run the unit tests**

Run: `cargo test -p tonearm-engine sound::fade`
Expected: PASS.

- [ ] **Step 5: Write the failing end-to-end tests**

Append to `crates/tonearm-engine/tests/sound.rs`:

```rust
fn sine_track(path: &Path, freq: f64, seconds: u32) {
    let rate = 48_000_u32;
    let samples: Vec<i32> = (0..rate * seconds)
        .flat_map(|i| {
            let t = f64::from(i) / f64::from(rate);
            #[allow(clippy::cast_possible_truncation)]
            let v = (16_000.0 * (2.0 * std::f64::consts::PI * freq * t).sin()) as i32;
            [v, v]
        })
        .collect();
    write_wav(path, rate, 16, 2, &samples);
}

fn play_two(a: TrackSpec, b: TrackSpec, fade: Option<u32>) -> (Vec<i32>, Vec<Event>) {
    let output = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(output.clone()));
    player.send(Command::SetCrossfade(fade));
    player.send(Command::Load { queue: vec![a, b], start: 0, play: true });
    let seen = until_ended(&events);
    (output.log().int, seen)
}

#[test]
fn crossfade_overlaps_tracks_at_a_steady_level() {
    let dir = tempfile::tempdir().unwrap();
    let (pa, pb) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
    sine_track(&pa, 1000.0, 4);
    sine_track(&pb, 1500.0, 4);
    let (out, events) = play_two(TrackSpec::file("a", &pa), TrackSpec::file("b", &pb), Some(1));
    // 4 s + 4 s overlapping by about 1 s.
    let seconds = out.len() as f64 / 2.0 / 48_000.0;
    assert!((seconds - 7.0).abs() < 0.1, "{seconds}");
    // Equal power: the level stays steady through the fade (50 ms windows, left channel).
    let left: Vec<f64> = out.iter().step_by(2).map(|v| f64::from(*v)).collect();
    let rms = |w: &[f64]| (w.iter().map(|v| v * v).sum::<f64>() / w.len() as f64).sqrt();
    let reference = rms(&left[0..2400]);
    for w in left[48_000..48_000 * 6].chunks_exact(2400) {
        let db = 20.0 * (rms(w) / reference).log10();
        assert!(db.abs() < 0.5, "{db} dB");
    }
    assert!(events.iter().any(|e| matches!(e, Event::SignalPath(p)
        if p.stages.iter().any(|s| s.summary.contains("Crossfade")))));
}

#[test]
fn same_album_and_format_changes_stay_gapless() {
    let dir = tempfile::tempdir().unwrap();
    let (pa, pb, pc) = (dir.path().join("a.wav"), dir.path().join("b.wav"), dir.path().join("c.wav"));
    let a = signal(48_000 * 3, 2, 16, 1);
    let b = signal(48_000 * 3, 2, 16, 2);
    write_wav(&pa, 48_000, 16, 2, &a);
    write_wav(&pb, 48_000, 16, 2, &b);
    write_wav(&pc, 44_100, 16, 2, &signal(44_100 * 3, 2, 16, 3));
    let album = |id: &str, p: &Path| TrackSpec { album_id: Some("7".into()), ..TrackSpec::file(id, p) };
    let (out, _) = play_two(album("a", &pa), album("b", &pb), Some(1));
    assert_eq!(out, [a.clone(), b].concat(), "same album: bit-perfect and gapless");
    let (out, _) = play_two(TrackSpec::file("a", &pa), TrackSpec::file("c", &pc), Some(1));
    assert_eq!(out.len(), a.len() + 44_100 * 3 * 2, "different rate: no overlap");
}
```

Add `#[allow(clippy::cast_precision_loss)]` at the top of the file if clippy flags
`out.len() as f64`.

- [ ] **Step 6: Run them to verify they fail**

Run: `cargo test -p tonearm-engine --test sound`
Expected: FAIL to compile (`SetCrossfade`, `album_id` not found).

- [ ] **Step 7: Add the album id and the command**

In `player.rs`:

1. `TrackSpec`: add after `end_ms`:

```rust
    /// The album this track belongs to. Consecutive tracks of one album never crossfade.
    pub album_id: Option<String>,
```

   and `album_id: None,` in `TrackSpec::file`. Then add `album_id: None,` to every other
   `TrackSpec { … }` literal; the compiler lists them (`tests/golden.rs` ×4,
   `apps/tonearm-app/src-tauri/src/device/tests.rs`, `server.rs`, `playback.rs`). In
   `playback.rs::to_specs` use `album_id: None` for now; Task 6 fills it.

2. `Command`: add after `SetSound`:

```rust
    /// Fade length in seconds for automatic track changes, or `None` for no crossfade.
    SetCrossfade(Option<u32>),
```

3. `Engine` fields:

```rust
    /// Crossfade length in seconds, when on.
    crossfade: Option<u32>,
    /// The outgoing track and the mix while a crossfade runs.
    fade: Option<(Current, crate::sound::fade::FadeMix)>,
    /// Set once this track's fade was considered, so it's decided once.
    fade_checked: bool,
```

   initialised to `None`, `None`, `false` in `new`.

4. `handle`: next to `SetSound`:

```rust
            Command::SetCrossfade(seconds) => {
                self.crossfade = seconds.map(|s| s.clamp(1, 15));
                self.fade_checked = false;
            }
```

5. `Engine::flush` drops a running fade (skips, seeks, loads and stop all flush):

```rust
    fn flush(&mut self) {
        self.fade = None;
        self.tap.clear();
        if let Some(k) = self.sink.as_mut() {
            k.flush();
        }
    }
```

   and in `seek`, inside the `Ok(()) =>` arm, add `self.fade_checked = false;` right after
   `self.flush();`, so a seek back before the fade point fades again.

6. Factor the success branch of `open_current` into a helper, and use it:

```rust
    /// Makes `cur` the playing track at `self.index`.
    fn became_current(&mut self, cur: Current) {
        self.current = Some(cur);
        self.last_position_ms = None;
        self.fade_checked = false;
        self.emit(Event::Track {
            index: self.index,
            id: self.queue[self.index].id.clone(),
        });
        self.report();
        self.prepare_next();
    }
```

   In `open_current`: `Ok(cur) => { self.became_current(cur); return; }`.

7. `report` passes the fade: `let processing = processing_stage(k, self.fade.is_some());`.

8. `advance` starts with `self.fade = None;`.

- [ ] **Step 8: Start, mix and end fades**

Add to `impl Engine` in `player.rs`:

```rust
    /// Near the end of a track, starts fading into the prepared next one when the rules allow.
    fn maybe_start_fade(&mut self) {
        if self.fade.is_some() || self.fade_checked {
            return;
        }
        let Some(seconds) = self.crossfade else { return };
        let Some((format, end, position, start)) = self.current.as_ref().and_then(|c| {
            let info = c.decoder.info();
            let end = c.decoder.end().or(info.total_frames)?;
            Some((info.format, end, c.decoder.position(), c.start_frame))
        }) else {
            self.fade_checked = true;
            return;
        };
        let remaining = end.saturating_sub(position);
        if remaining > u64::from(seconds) * u64::from(format.sample_rate) {
            return;
        }
        self.fade_checked = true;
        let (Some(next), Some((i, rx))) = (self.next_index(), self.prepared.take()) else {
            return;
        };
        // Never wait here: a next track that isn't open yet just plays without a fade.
        let incoming = match rx.try_recv() {
            Ok(Ok(c)) if i == next => c,
            Ok(result) => {
                self.prepared = Some((i, ready(result)));
                return;
            }
            Err(_) => {
                self.prepared = Some((i, rx));
                return;
            }
        };
        let in_info = incoming.decoder.info();
        let in_len = incoming
            .decoder
            .end()
            .or(in_info.total_frames)
            .map(|e| e.saturating_sub(incoming.start_frame));
        let check = crate::sound::fade::FadeCheck {
            seconds: Some(seconds),
            repeat_one: self.repeat == Repeat::One,
            albums: (
                self.queue[self.index].album_id.as_deref(),
                self.queue[next].album_id.as_deref(),
            ),
            formats: (format, in_info.format),
            lengths: (Some(end.saturating_sub(start)), in_len),
        };
        if crate::sound::fade::fade_frames(&check).is_none() {
            self.prepared = Some((i, ready(Ok(incoming))));
            return;
        }
        let Some(outgoing) = self.current.take() else { return };
        self.fade = Some((outgoing, crate::sound::fade::FadeMix::new(format, remaining)));
        self.index = next;
        self.became_current(incoming);
    }

    /// During a fade, mixes the outgoing track under an incoming block.
    fn mix_fade(&mut self, block: Block) -> Block {
        let Some((outgoing, mix)) = self.fade.as_mut() else {
            return block;
        };
        let channels = usize::from(outgoing.decoder.info().format.channels.max(1));
        let frames = block.len() / channels;
        while mix.wants_outgoing(frames) {
            match outgoing.decoder.next_block() {
                Ok(Some(b)) => mix.push_outgoing(&b),
                Ok(None) | Err(_) => mix.outgoing_ended(),
            }
        }
        let mixed = mix.mix(&block);
        if mix.finished() {
            self.fade = None;
            self.report();
        }
        mixed
    }
```

and the free function next to `open_track`:

```rust
/// A receiver that already holds `result`, to put an opened track back.
fn ready(result: tonearm_core::Result<Current>) -> Receiver<tonearm_core::Result<Current>> {
    let (tx, rx) = mpsc::channel();
    let _ = tx.send(result);
    rx
}
```

In `pump`: call `self.maybe_start_fade();` as its first line, and in the `Ok(Some(block))` arm,
right after `let format = cur.decoder.info().format;`, add `let block = self.mix_fade(block);`.

- [ ] **Step 9: Run all engine tests**

Run: `cargo test -p tonearm-engine`
Expected: all PASS.

- [ ] **Step 10: Lint and commit**

Run: `cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

```bash
git add crates/tonearm-engine apps/tonearm-app/src-tauri/src
git commit -m "feat(engine): equal-power crossfade on automatic track changes

Never within an album, across a format change, with DSD, Repeat one or
short tracks; skips, seeks and stop cut the fade.

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---
### Task 6: App settings store and commands

**Files:**
- Create: `apps/tonearm-app/src-tauri/src/sound.rs`
- Modify: `apps/tonearm-app/src-tauri/src/playback.rs`, `apps/tonearm-app/src-tauri/src/lib.rs`,
  `apps/tonearm-app/src-tauri/src/android.rs`,
  `apps/tonearm-app/src-tauri/gen/android/app/src/main/java/io/github/azazel55605/tonearm/AudioBridge.kt`

**Interfaces:**
- Consumes: `SoundStore`, `builtin_presets` (Task 1); `Command::SetSound`, `SetCrossfade`,
  `TrackSpec.album_id` (Tasks 4–5).
- Produces (called from the UI in Task 10):
  - `sound_get() -> { store: SoundStore, builtins: EqPreset[], notice: string | null }`
  - `sound_set(store: SoundStore, save: bool)`: applies now; writes `sound.json` when `save`
  - `sound_export(name: string, text: string) -> string | null`: desktop saves to Downloads and
    returns the path; Android opens the share sheet and returns `null`
  - `QueueTrack.albumId?: number` in `player_load` / `player_insert` payloads

- [ ] **Step 1: Write the failing tests**

`apps/tonearm-app/src-tauri/src/sound.rs`, tests only:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), (SoundStore::default(), None));
    }

    #[test]
    fn a_broken_file_is_set_aside_with_a_notice() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("sound.json"), "{not json").unwrap();
        let (store, notice) = load(dir.path());
        assert_eq!(store, SoundStore::default());
        assert!(notice.unwrap().contains("sound.json.bad"));
        assert!(dir.path().join("sound.json.bad").exists());
        assert!(!dir.path().join("sound.json").exists());
    }

    #[test]
    fn values_are_clamped_on_load() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("sound.json"),
            r#"{"crossfade":{"enabled":true,"seconds":99}}"#,
        )
        .unwrap();
        assert_eq!(load(dir.path()).0.crossfade.seconds, 15);
    }

    #[test]
    fn export_names_are_safe_and_unique() {
        assert_eq!(file_name("HD 650 / AutoEQ"), "HD 650 _ AutoEQ.txt");
        assert_eq!(file_name("  "), "EQ preset.txt");
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("A.txt"), "").unwrap();
        assert_eq!(unique_path(dir.path(), "A.txt"), dir.path().join("A (2).txt"));
        assert_eq!(unique_path(dir.path(), "B.txt"), dir.path().join("B.txt"));
    }
}
```

Add `mod sound;` to `lib.rs` next to `mod visualizer;`. In `playback.rs` tests add:

```rust
    #[test]
    fn queue_tracks_carry_their_album() {
        let t: QueueTrack = serde_json::from_value(serde_json::json!(
            {"id": 5, "fileName": "a.flac", "endMs": null, "albumId": 9}
        ))
        .unwrap();
        assert_eq!(t.album_id, Some(9));
        let old: QueueTrack =
            serde_json::from_value(serde_json::json!({"id": 5, "fileName": "a.flac", "endMs": null}))
                .unwrap();
        assert_eq!(old.album_id, None);
    }
```

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p tonearm-app sound` (use the package name from
`apps/tonearm-app/src-tauri/Cargo.toml` if it differs)
Expected: FAIL to compile.

- [ ] **Step 3: Write the store and commands**

Above the tests in `sound.rs`:

```rust
//! Sound settings: EQ presets, per-output EQ and crossfeed, and crossfade, kept in
//! `sound.json` in the app's config folder. The engine gets the current output's settings.

use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use serde::Serialize;
use tonearm_core::sound::{EqPreset, SoundStore, builtin_presets};

use crate::AppState;

const FILE: &str = "sound.json";

/// Reads `sound.json`. A file that can't be read is renamed to `sound.json.bad`, defaults are
/// used, and the notice is shown once.
pub fn load(dir: &Path) -> (SoundStore, Option<String>) {
    let path = dir.join(FILE);
    let Ok(bytes) = std::fs::read(&path) else {
        return (SoundStore::default(), None);
    };
    match serde_json::from_slice::<SoundStore>(&bytes) {
        Ok(mut store) => {
            store.validate();
            (store, None)
        }
        Err(_) => {
            let _ = std::fs::rename(&path, dir.join("sound.json.bad"));
            (
                SoundStore::default(),
                Some(
                    "Sound settings couldn't be read, so EQ, crossfeed and crossfade were reset. \
                     The old file was kept as sound.json.bad."
                        .into(),
                ),
            )
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundView {
    store: SoundStore,
    builtins: Vec<EqPreset>,
    notice: Option<String>,
}

#[tauri::command]
pub fn sound_get(state: tauri::State<'_, AppState>) -> SoundView {
    let notice = state
        .sound_notice
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    SoundView {
        store: state.playback().sound().clone(),
        builtins: builtin_presets(),
        notice,
    }
}

/// Applies the settings to the engine now, and stores them when `save` is set (the editor
/// applies while you drag and saves when you leave it).
#[tauri::command]
pub fn sound_set(
    state: tauri::State<'_, AppState>,
    mut store: SoundStore,
    save: bool,
) -> Result<(), String> {
    store.validate();
    if save {
        crate::save_json(&state.config_dir.join(FILE), &store)?;
    }
    state.playback().set_sound(store);
    Ok(())
}

/// Shares an exported preset: saved to Downloads on desktop, the share sheet on Android.
#[tauri::command]
pub async fn sound_export(
    app: tauri::AppHandle,
    name: String,
    text: String,
) -> Result<Option<String>, String> {
    #[cfg(target_os = "android")]
    {
        let _ = &app;
        crate::android::share_text(&name, &text)?;
        Ok(None)
    }
    #[cfg(not(target_os = "android"))]
    {
        use tauri::Manager;
        let dir = app.path().download_dir().map_err(|e| e.to_string())?;
        let path = unique_path(&dir, &file_name(&name));
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        Ok(Some(path.display().to_string()))
    }
}

/// A file name for a preset: letters, digits, spaces and `-_.()` kept, the rest `_`.
#[cfg_attr(target_os = "android", allow(dead_code))]
fn file_name(name: &str) -> String {
    let safe: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_.()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = safe.trim();
    format!("{}.txt", if safe.is_empty() { "EQ preset" } else { safe })
}

/// `dir/file`, or `dir/stem (2).ext`, `(3)`, … when taken.
#[cfg_attr(target_os = "android", allow(dead_code))]
fn unique_path(dir: &Path, file: &str) -> PathBuf {
    let first = dir.join(file);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}).{ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}
```

In `playback.rs`:

1. `QueueTrack`: add after `end_ms`:

```rust
    /// The library album, so consecutive tracks of one album never crossfade.
    #[serde(default)]
    pub album_id: Option<i64>,
```

   (Add `album_id: None` to any `QueueTrack { … }` literal the compiler lists.)

2. `to_specs`: `album_id: t.album_id.map(|a| a.to_string()),`.

3. `Playback`: add field `sound: tonearm_core::sound::SoundStore,`, initialise it with
   `SoundStore::default()` in `start`, and add:

```rust
    pub fn sound(&self) -> &tonearm_core::sound::SoundStore {
        &self.sound
    }

    /// Replaces the sound settings and applies the current output's.
    pub fn set_sound(&mut self, store: tonearm_core::sound::SoundStore) {
        self.sound = store;
        self.apply_sound();
    }

    /// Sends the current output's EQ and crossfeed, and the crossfade length, to the engine.
    fn apply_sound(&self) {
        self.player.send(Command::SetSound(self.sound.resolve(&self.output)));
        self.player.send(Command::SetCrossfade(self.sound.crossfade.seconds_if_enabled()));
    }
```

4. Call `self.apply_sound();` at the end of `set_output` and `set_desktop_output` (after
   `id.clone_into(&mut self.output);`). Every output change in the app goes through these two
   (`grep -n "set_output\|set_desktop_output" apps/tonearm-app/src-tauri/src/*.rs` to confirm).

In `lib.rs`:

1. `AppState`: add `sound_notice: Mutex<Option<String>>,`.
2. In `setup`, right before `app.manage(AppState {`:

```rust
    let (sound_store, sound_notice) = sound::load(&config_dir);
    let mut playback = playback;
    playback.set_sound(sound_store);
```

   and `sound_notice: Mutex::new(sound_notice),` in the `AppState { … }` literal.
3. Register `sound::sound_get, sound::sound_set, sound::sound_export,` in
   `tauri::generate_handler![…]` next to the visualizer commands.

Android, in `AudioBridge.kt` next to `copyAudioReport`:

```kotlin
    fun shareText(title: String, text: String) {
        val send = android.content.Intent(android.content.Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(android.content.Intent.EXTRA_TITLE, title)
            putExtra(android.content.Intent.EXTRA_SUBJECT, title)
            putExtra(android.content.Intent.EXTRA_TEXT, text)
        }
        context.startActivity(
            android.content.Intent.createChooser(send, title)
                .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
```

and in `android.rs` next to `copy_audio_report`:

```rust
pub fn share_text(title: &str, text: &str) -> std::result::Result<(), String> {
    with_bridge(|env, bridge| {
        let title = env.new_string(title)?;
        let text = env.new_string(text)?;
        env.call_method(
            bridge,
            jni_str!("shareText"),
            jni_sig!((JString, JString) -> void),
            &[(&title).into(), (&text).into()],
        )?
        .v()
    })
    .map_err(|e| e.to_string())
}
```

- [ ] **Step 4: Run the tests**

Run: `cargo test --workspace`
Expected: all PASS.

- [ ] **Step 5: Lint and commit**

Run: `cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings`

```bash
git add apps/tonearm-app/src-tauri
git commit -m "feat(app): store sound settings per output and apply them to the engine

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 7: Design-system sound model

**Files:**
- Create: `ui/packages/design/src/sound/types.ts`, `sound/response.ts`, `sound/apo.ts`,
  `sound/graphic.ts`, `sound/sound.test.ts`
- Modify: `ui/packages/design/src/index.ts`

**Interfaces:**
- Produces (used by Tasks 8–10):
  - Types `BandKind`, `EqBand`, `EqPreset`, `Crossfeed`, `OutputSound`, `Crossfade`,
    `SoundStore` (JSON shape of Task 1's Rust types)
  - `MAX_BANDS`, `GRAPHIC_FREQS`, `GRAPHIC_Q`, `GRAPHIC_RANGE_DB`, `DEFAULT_OUTPUT_SOUND`,
    `DEFAULT_CROSSFADE`, `CROSSFEED_LEVELS`, `BAND_KINDS`
  - `clampBand(b)`, `newPresetId()`, `emptyStore()`, `outputSound(store, id)`,
    `formatDb(v)`, `formatHz(f)`
  - `coefficients(band, rate?)`, `magnitudeDb(c, freq, rate?)`, `responseDb(preset, freq, rate?)`,
    `effectivePreampDb(preset, rate?)`, `isFlat(preset, rate?)`, `curvePoints(preset, count?)`
  - `parseApo(text, name) -> { preset, skipped }`, `ApoError`, `exportApo(preset)`,
    `skippedNotice(skipped)`
  - `isGraphicShape(bands)`, `flatGraphic(name)`, `toGraphic(preset)`

- [ ] **Step 1: Write the failing tests**

`ui/packages/design/src/sound/sound.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import responseFixture from "../../../../../fixtures/sound/response.json";
import storeFixture from "../../../../../fixtures/sound/store.json";
import { ApoError, exportApo, parseApo, skippedNotice } from "./apo";
import { flatGraphic, isGraphicShape, toGraphic } from "./graphic";
import { effectivePreampDb, isFlat, responseDb } from "./response";
import {
  GRAPHIC_FREQS,
  formatDb,
  formatHz,
  outputSound,
  type EqPreset,
  type SoundStore,
} from "./types";

describe("sound model", () => {
  it("matches the Rust response fixture", () => {
    const preset = responseFixture.preset as EqPreset;
    for (const [f, db] of responseFixture.points as [number, number][]) {
      expect(responseDb(preset, f, responseFixture.rate)).toBeCloseTo(db, 6);
    }
    expect(effectivePreampDb(preset, responseFixture.rate)).toBeCloseTo(
      responseFixture.effectivePreampDb,
      6,
    );
  });

  it("reads the shared store and defaults unknown outputs", () => {
    const store = storeFixture as SoundStore;
    expect(outputSound(store, "hw:CARD=DAC").crossfeed).toBe("medium");
    expect(outputSound(store, "nowhere")).toEqual({ preset: null, bypass: false, crossfeed: "off" });
  });

  it("knows a flat preset", () => {
    expect(isFlat(flatGraphic("Flat"))).toBe(true);
    const boosted = flatGraphic("B");
    boosted.bands[0] = { ...boosted.bands[0]!, gainDb: 3 };
    expect(isFlat(boosted)).toBe(false);
  });

  it("formats values for labels", () => {
    expect(formatDb(2)).toBe("+2.0 dB");
    expect(formatDb(-6.06)).toBe("−6.1 dB");
    expect(formatDb(-0.01)).toBe("0.0 dB");
    expect(formatHz(125)).toBe("125 Hz");
    expect(formatHz(1500)).toBe("1.5 kHz");
    expect(formatHz(16000)).toBe("16 kHz");
  });
});

describe("Equalizer APO files", () => {
  const autoEq = [
    "Preamp: -6.1 dB",
    "Filter 1: ON LSC Fc 105 Hz Gain 6.5 dB Q 0.70",
    "Filter 2: ON PK Fc 3200 Hz Gain -2.6 dB Q 3.00",
    "Filter 3: OFF PK Fc 5000 Hz Gain 2.0 dB Q 1.00",
    "Filter 4: ON LP Fc 18000 Hz",
  ].join("\n");

  it("imports AutoEQ presets and reports what it skipped", () => {
    const { preset, skipped } = parseApo(autoEq, "HD 650");
    expect(preset.name).toBe("HD 650");
    expect(preset.preampDb).toBe(-6.1);
    expect(preset.autoHeadroom).toBe(false);
    expect(preset.bands).toEqual([
      { kind: "lowShelf", freqHz: 105, gainDb: 6.5, q: 0.7 },
      { kind: "peak", freqHz: 3200, gainDb: -2.6, q: 3 },
    ]);
    expect(preset.id).toMatch(/^user:/);
    expect(skippedNotice(skipped)).toBe("2 filters were skipped: Filter 3 (off), Filter 4 (LP).");
    expect(skippedNotice([])).toBeNull();
  });

  it("refuses files it can't hold", () => {
    const many = Array.from({ length: 11 }, (_, i) => `Filter ${i + 1}: ON PK Fc 1000 Hz Gain 1 dB Q 1`);
    expect(() => parseApo(many.join("\n"), "x")).toThrow(ApoError);
    expect(() => parseApo(many.join("\n"), "x")).toThrow("up to 10");
    expect(() => parseApo("Preamp: -3 dB", "x")).toThrow("No filters");
  });

  it("exports what it imports", () => {
    const parametric = parseApo(autoEq, "HD 650").preset;
    const auto = { ...parametric, autoHeadroom: true, preampDb: -2 };
    for (const p of [parametric, auto, flatGraphic("Mine")]) {
      const back = parseApo(exportApo(p), p.name).preset;
      expect({ ...back, id: p.id }).toEqual(p);
    }
  });
});

describe("graphic presets", () => {
  it("converts a parametric preset to ten bands", () => {
    const peak: EqPreset = {
      id: "user:p",
      name: "Peak",
      preampDb: 0,
      autoHeadroom: true,
      graphic: false,
      bands: [{ kind: "peak", freqHz: 1000, gainDb: 6, q: 1 }],
    };
    const g = toGraphic(peak);
    expect(isGraphicShape(g.bands)).toBe(true);
    expect(g.graphic).toBe(true);
    expect(g.name).toBe("Peak (10 bands)");
    expect(g.id).not.toBe(peak.id);
    expect(g.bands[5]?.gainDb).toBe(6);
    expect(g.bands[0]?.gainDb).toBe(0);
    expect(g.bands.map((b) => b.freqHz)).toEqual([...GRAPHIC_FREQS]);
  });
});
```

- [ ] **Step 2: Run them to verify they fail**

Run: `pnpm --filter @tonearm/design exec vitest run src/sound`
Expected: FAIL (modules not found).

- [ ] **Step 3: Write the model**

`ui/packages/design/src/sound/types.ts`:

```ts
/** Sound settings, in the JSON shape of `tonearm_core::sound`. */

export type BandKind = "peak" | "lowShelf" | "highShelf";

export interface EqBand {
  kind: BandKind;
  freqHz: number;
  gainDb: number;
  q: number;
}

export interface EqPreset {
  /** `builtin:<name>` for starters, `user:<uuid>` for the user's own. */
  id: string;
  name: string;
  preampDb: number;
  /** Lowers the preamp by the curve's largest boost, so boosts can't clip. */
  autoHeadroom: boolean;
  /** Ten Peak bands at GRAPHIC_FREQS, edited with sliders. */
  graphic: boolean;
  bands: EqBand[];
}

export type Crossfeed = "off" | "light" | "medium" | "strong";

export interface OutputSound {
  preset: string | null;
  bypass: boolean;
  crossfeed: Crossfeed;
}

export interface Crossfade {
  enabled: boolean;
  seconds: number;
}

export interface SoundStore {
  presets: EqPreset[];
  outputs: Record<string, OutputSound>;
  crossfade: Crossfade;
}

export const MAX_BANDS = 10;
export const GRAPHIC_FREQS = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000] as const;
export const GRAPHIC_Q = 1.41;
/** Graphic sliders run from −12 to +12 dB. */
export const GRAPHIC_RANGE_DB = 12;

export const DEFAULT_OUTPUT_SOUND: OutputSound = { preset: null, bypass: false, crossfeed: "off" };
export const DEFAULT_CROSSFADE: Crossfade = { enabled: false, seconds: 6 };

export const CROSSFEED_LEVELS: readonly { value: Crossfeed; label: string }[] = [
  { value: "off", label: "Off" },
  { value: "light", label: "Light" },
  { value: "medium", label: "Medium" },
  { value: "strong", label: "Strong" },
];

export const BAND_KINDS: readonly { value: BandKind; label: string }[] = [
  { value: "peak", label: "Peak" },
  { value: "lowShelf", label: "Low shelf" },
  { value: "highShelf", label: "High shelf" },
];

const clamp = (v: number, lo: number, hi: number, fallback: number) =>
  Number.isFinite(v) ? Math.min(hi, Math.max(lo, v)) : fallback;

/** The band within the supported ranges (same limits as the engine). */
export function clampBand(b: EqBand): EqBand {
  return {
    kind: b.kind,
    freqHz: clamp(b.freqHz, 20, 20000, 1000),
    gainDb: clamp(b.gainDb, -24, 24, 0),
    q: clamp(b.q, 0.1, 10, 0.71),
  };
}

export const clampPreamp = (v: number) => clamp(v, -24, 24, 0);

export function newPresetId(): string {
  return `user:${crypto.randomUUID()}`;
}

export function emptyStore(): SoundStore {
  return { presets: [], outputs: {}, crossfade: { ...DEFAULT_CROSSFADE } };
}

export function outputSound(store: SoundStore, outputId: string): OutputSound {
  return store.outputs[outputId] ?? { ...DEFAULT_OUTPUT_SOUND };
}

/** "+2.0 dB", "−6.1 dB" (true minus sign), "0.0 dB". */
export function formatDb(v: number, unit = true): string {
  const r = Math.round(v * 10) / 10;
  const text = `${r < 0 ? "−" : r > 0 ? "+" : ""}${Math.abs(r).toFixed(1)}`;
  return unit ? `${text} dB` : text;
}

/** "125 Hz", "1 kHz", "1.5 kHz". */
export function formatHz(f: number): string {
  return f >= 1000 ? `${Number((f / 1000).toFixed(1))} kHz` : `${Math.round(f)} Hz`;
}
```

`ui/packages/design/src/sound/response.ts` (the same maths as `tonearm_core::sound`):

```ts
import type { EqBand, EqPreset } from "./types";

export interface Coefficients {
  b0: number;
  b1: number;
  b2: number;
  a1: number;
  a2: number;
}

/** RBJ Audio EQ Cookbook coefficients, normalised to a0 = 1. Shelves use Q for their slope. */
export function coefficients(band: EqBand, rate = 48000): Coefficients {
  const f0 = Math.min(band.freqHz, rate * 0.49);
  const a = Math.pow(10, band.gainDb / 40);
  const w0 = (2 * Math.PI * f0) / rate;
  const sin = Math.sin(w0);
  const cos = Math.cos(w0);
  const alpha = sin / (2 * band.q);
  const s = 2 * Math.sqrt(a) * alpha;
  let r: [number, number, number, number, number, number];
  switch (band.kind) {
    case "peak":
      r = [1 + alpha * a, -2 * cos, 1 - alpha * a, 1 + alpha / a, -2 * cos, 1 - alpha / a];
      break;
    case "lowShelf":
      r = [
        a * (a + 1 - (a - 1) * cos + s),
        2 * a * (a - 1 - (a + 1) * cos),
        a * (a + 1 - (a - 1) * cos - s),
        a + 1 + (a - 1) * cos + s,
        -2 * (a - 1 + (a + 1) * cos),
        a + 1 + (a - 1) * cos - s,
      ];
      break;
    case "highShelf":
      r = [
        a * (a + 1 + (a - 1) * cos + s),
        -2 * a * (a - 1 + (a + 1) * cos),
        a * (a + 1 + (a - 1) * cos - s),
        a + 1 - (a - 1) * cos + s,
        2 * (a - 1 - (a + 1) * cos),
        a + 1 - (a - 1) * cos - s,
      ];
      break;
  }
  const [b0, b1, b2, a0, a1, a2] = r;
  return { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 };
}

export function magnitudeDb(c: Coefficients, freq: number, rate = 48000): number {
  const w = (2 * Math.PI * freq) / rate;
  const nr = c.b0 + c.b1 * Math.cos(w) + c.b2 * Math.cos(2 * w);
  const ni = -(c.b1 * Math.sin(w) + c.b2 * Math.sin(2 * w));
  const dr = 1 + c.a1 * Math.cos(w) + c.a2 * Math.cos(2 * w);
  const di = -(c.a1 * Math.sin(w) + c.a2 * Math.sin(2 * w));
  return 10 * Math.log10((nr * nr + ni * ni) / (dr * dr + di * di));
}

/** The bands' combined gain at `freq`, without the preamp. */
export function responseDb(preset: Pick<EqPreset, "bands">, freq: number, rate = 48000): number {
  return preset.bands.reduce((sum, b) => sum + magnitudeDb(coefficients(b, rate), freq, rate), 0);
}

/** The preamp actually applied: with auto headroom, minus the largest boost (1/12-octave grid). */
export function effectivePreampDb(
  preset: Pick<EqPreset, "bands" | "preampDb" | "autoHeadroom">,
  rate = 48000,
): number {
  if (!preset.autoHeadroom) return preset.preampDb;
  let peak = 0;
  for (let k = 0; k <= 120; k++) {
    const f = Math.min(20 * Math.pow(2, k / 12), 20000);
    if (f >= rate / 2) break;
    peak = Math.max(peak, responseDb(preset, f, rate));
  }
  return preset.preampDb - peak;
}

export function isFlat(preset: EqPreset, rate = 48000): boolean {
  return (
    preset.bands.every((b) => Math.abs(b.gainDb) < 1e-9) &&
    Math.abs(effectivePreampDb(preset, rate)) < 1e-9
  );
}

/** Points from 20 Hz to 20 kHz, evenly spaced on a log scale, for drawing the curve. */
export function curvePoints(preset: EqPreset, count = 200): { freq: number; db: number }[] {
  return Array.from({ length: count + 1 }, (_, i) => {
    const freq = 20 * Math.pow(1000, i / count);
    return { freq, db: responseDb(preset, freq) };
  });
}
```

`ui/packages/design/src/sound/graphic.ts`:

```ts
import { responseDb } from "./response";
import {
  GRAPHIC_FREQS,
  GRAPHIC_Q,
  GRAPHIC_RANGE_DB,
  newPresetId,
  type EqBand,
  type EqPreset,
} from "./types";

/** True when the bands are the graphic EQ's ten Peak bands. */
export function isGraphicShape(bands: readonly EqBand[]): boolean {
  return (
    bands.length === GRAPHIC_FREQS.length &&
    bands.every(
      (b, i) => b.kind === "peak" && b.freqHz === GRAPHIC_FREQS[i] && Math.abs(b.q - GRAPHIC_Q) < 1e-9,
    )
  );
}

export function flatGraphic(name: string): EqPreset {
  return {
    id: newPresetId(),
    name,
    preampDb: 0,
    autoHeadroom: true,
    graphic: true,
    bands: GRAPHIC_FREQS.map((freqHz) => ({ kind: "peak", freqHz, gainDb: 0, q: GRAPHIC_Q })),
  };
}

/** A new graphic preset approximating `preset`: each band takes the curve's gain at its
 * frequency, rounded to 0.5 dB. The original is left as it is. */
export function toGraphic(preset: EqPreset): EqPreset {
  return {
    ...flatGraphic(`${preset.name} (10 bands)`),
    preampDb: preset.preampDb,
    autoHeadroom: preset.autoHeadroom,
    bands: GRAPHIC_FREQS.map((freqHz) => {
      const g = Math.round(responseDb(preset, freqHz) * 2) / 2;
      const gainDb = Math.min(GRAPHIC_RANGE_DB, Math.max(-GRAPHIC_RANGE_DB, g)) || 0;
      return { kind: "peak", freqHz, gainDb, q: GRAPHIC_Q };
    }),
  };
}
```

(`|| 0` turns `-0` into `0`, so `toEqual` comparisons and labels stay clean.)

`ui/packages/design/src/sound/apo.ts`:

```ts
import { isGraphicShape } from "./graphic";
import { MAX_BANDS, clampBand, clampPreamp, newPresetId, type BandKind, type EqBand, type EqPreset } from "./types";

/** A file Tonearm can't turn into a preset; the message says why. */
export class ApoError extends Error {}

const KINDS: Record<string, BandKind> = { PK: "peak", PEQ: "peak", LSC: "lowShelf", HSC: "highShelf" };
const CODES: Record<BandKind, string> = { peak: "PK", lowShelf: "LSC", highShelf: "HSC" };
const FILTER = /^filter\s*(\d*)\s*:\s*(on|off)\s+([a-z]+)(.*)$/i;
const PREAMP = /^preamp\s*:\s*(-?[\d.]+)\s*db/i;
const AUTO = /^#\s*auto headroom:\s*(on|off)/i;

function param(rest: string, key: string): number | undefined {
  const m = new RegExp(`\\b${key}\\s+(-?[\\d.]+)`, "i").exec(rest);
  return m ? Number(m[1]) : undefined;
}

/** Reads an Equalizer APO / AutoEQ `ParametricEQ.txt`. Unsupported or disabled filters are
 * skipped and listed. */
export function parseApo(text: string, name: string): { preset: EqPreset; skipped: string[] } {
  const bands: EqBand[] = [];
  const skipped: string[] = [];
  let preampDb = 0;
  let hasPreamp = false;
  let auto: boolean | undefined;
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    const autoMatch = AUTO.exec(line);
    if (autoMatch) {
      auto = autoMatch[1]?.toLowerCase() === "on";
      continue;
    }
    if (line.startsWith("#") || line === "") continue;
    const pre = PREAMP.exec(line);
    if (pre) {
      preampDb = Number(pre[1]);
      hasPreamp = true;
      continue;
    }
    const m = FILTER.exec(line);
    if (!m) continue;
    const label = `Filter ${m[1] || bands.length + skipped.length + 1}`;
    const type = (m[3] ?? "").toUpperCase();
    const kind = KINDS[type];
    if (m[2]?.toLowerCase() === "off") {
      skipped.push(`${label} (off)`);
      continue;
    }
    if (!kind) {
      skipped.push(`${label} (${type})`);
      continue;
    }
    const rest = m[4] ?? "";
    const freqHz = param(rest, "Fc");
    const gainDb = param(rest, "Gain");
    if (freqHz === undefined || gainDb === undefined) {
      skipped.push(`${label} (incomplete)`);
      continue;
    }
    bands.push(clampBand({ kind, freqHz, gainDb, q: param(rest, "Q") ?? 0.71 }));
  }
  if (bands.length > MAX_BANDS) {
    throw new ApoError(`This file has ${bands.length} filters. Tonearm presets hold up to 10.`);
  }
  if (bands.length === 0) throw new ApoError("No filters Tonearm can use were found in this file.");
  return {
    preset: {
      id: newPresetId(),
      name,
      preampDb: clampPreamp(preampDb),
      autoHeadroom: auto ?? !hasPreamp,
      graphic: isGraphicShape(bands),
      bands,
    },
    skipped,
  };
}

/** Writes a preset in the same format. Auto headroom goes in a comment that APO ignores. */
export function exportApo(preset: EqPreset): string {
  const lines = [
    `# ${preset.name}`,
    "# Exported from Tonearm",
    `# Auto headroom: ${preset.autoHeadroom ? "on" : "off"}`,
    `Preamp: ${preset.preampDb} dB`,
    ...preset.bands.map(
      (b, i) => `Filter ${i + 1}: ON ${CODES[b.kind]} Fc ${b.freqHz} Hz Gain ${b.gainDb} dB Q ${b.q}`,
    ),
  ];
  return `${lines.join("\n")}\n`;
}

/** "2 filters were skipped: Filter 3 (off), Filter 4 (LP).", or null. */
export function skippedNotice(skipped: string[]): string | null {
  if (skipped.length === 0) return null;
  const n = skipped.length;
  return `${n} ${n === 1 ? "filter was" : "filters were"} skipped: ${skipped.join(", ")}.`;
}
```

Add to `ui/packages/design/src/index.ts`:

```ts
export * from "./sound/types";
export * from "./sound/response";
export * from "./sound/apo";
export * from "./sound/graphic";
```

- [ ] **Step 4: Run the tests**

Run: `pnpm --filter @tonearm/design exec vitest run src/sound`
Expected: PASS.

- [ ] **Step 5: Lint and commit**

Run: `pnpm exec prettier --write ui/packages/design/src/sound ui/packages/design/src/index.ts && pnpm lint && pnpm --filter @tonearm/design typecheck`

```bash
git add ui/packages/design/src/sound ui/packages/design/src/index.ts
git commit -m "feat(design): sound settings model, EQ response and APO import/export

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 8: EQ building blocks

**Files:**
- Create: `ui/packages/design/src/components/Segmented.tsx`, `EqCurve.tsx`, `GraphicEq.tsx`,
  `BandTable.tsx`, `BandSheet.tsx`, `sound.test.tsx`
- Modify: `ui/packages/design/src/components/Form.tsx` (`hideLabel`),
  `ui/packages/design/src/styles/components.css`, `ui/packages/design/src/index.ts`

**Interfaces:**
- Consumes: Task 7's model.
- Produces:
  - `Segmented<T>({ label, options, value, onChange, disabled?, className? })`
  - `EqCurve({ preset, selected?, onSelect?, onBandChange?, className? })`
  - `GraphicEq({ preset, onChange })`
  - `BandTable({ preset, selected?, onSelect?, onChange })`
  - `BandSheet({ preset, onChange })`
  - `TextField` and `SelectField` accept `hideLabel?: boolean`

- [ ] **Step 1: Write the failing tests**

`ui/packages/design/src/components/sound.test.tsx`:

```tsx
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { flatGraphic } from "../sound/graphic";
import type { EqPreset } from "../sound/types";
import { BandSheet } from "./BandSheet";
import { BandTable } from "./BandTable";
import { EqCurve } from "./EqCurve";
import { GraphicEq } from "./GraphicEq";
import { Segmented } from "./Segmented";

afterEach(cleanup);

const parametric: EqPreset = {
  id: "user:p",
  name: "P",
  preampDb: 0,
  autoHeadroom: true,
  graphic: false,
  bands: [
    { kind: "lowShelf", freqHz: 105, gainDb: 6.5, q: 0.7 },
    { kind: "peak", freqHz: 3200, gainDb: -2.6, q: 3 },
  ],
};

describe("EQ building blocks", () => {
  it("Segmented is a labelled radio group", () => {
    const onChange = vi.fn();
    render(
      <Segmented
        label="Crossfeed"
        options={[
          { value: "off", label: "Off" },
          { value: "light", label: "Light" },
        ]}
        value="off"
        onChange={onChange}
      />,
    );
    expect(screen.getByRole("radiogroup", { name: "Crossfeed" })).toBeTruthy();
    expect(screen.getByRole("radio", { name: "Off" })).toHaveProperty("checked", true);
    fireEvent.click(screen.getByRole("radio", { name: "Light" }));
    expect(onChange).toHaveBeenCalledWith("light");
  });

  it("the curve is one labelled image with a dot per band", () => {
    const { container } = render(<EqCurve preset={parametric} />);
    expect(screen.getByRole("img", { name: "EQ curve" })).toBeTruthy();
    expect(container.querySelectorAll(".ta-eq-curve__dot")).toHaveLength(2);
  });

  it("graphic sliders say their band and value, step 0.5 dB and reset on double-click", () => {
    const preset = flatGraphic("G");
    const onChange = vi.fn();
    render(<GraphicEq preset={preset} onChange={onChange} />);
    const slider = screen.getByRole("slider", { name: "125 Hz" });
    expect(slider.getAttribute("aria-valuetext")).toBe("125 Hz, 0.0 dB");
    expect(slider.getAttribute("step")).toBe("0.5");
    fireEvent.change(slider, { target: { value: "2" } });
    expect(onChange.mock.calls[0]?.[0].bands[2].gainDb).toBe(2);
    fireEvent.doubleClick(slider);
    expect(onChange.mock.calls[1]?.[0].bands[2].gainDb).toBe(0);
  });

  it("the band table edits, removes and adds bands", () => {
    const onChange = vi.fn();
    render(<BandTable preset={parametric} onChange={onChange} />);
    const gain = screen.getByRole("spinbutton", { name: "Band 2 gain in dB" });
    fireEvent.change(gain, { target: { value: "-4" } });
    fireEvent.blur(gain);
    expect(onChange.mock.calls[0]?.[0].bands[1].gainDb).toBe(-4);
    fireEvent.click(screen.getByRole("button", { name: "Remove band 1" }));
    expect(onChange.mock.calls[1]?.[0].bands).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Add band" }));
    expect(onChange.mock.calls[2]?.[0].bands).toHaveLength(3);
  });

  it("the phone band sheet steps a band's values", () => {
    const onChange = vi.fn();
    render(<BandSheet preset={parametric} onChange={onChange} />);
    fireEvent.click(screen.getByRole("button", { name: /^2 · Peak · 3.2 kHz · −2.6 dB$/ }));
    fireEvent.click(screen.getByRole("button", { name: "Raise gain" }));
    expect(onChange.mock.calls[0]?.[0].bands[1].gainDb).toBe(-2.1);
  });
});
```

If the band-sheet test can't find the dialog content because `Dialog` uses `<dialog>` and jsdom
lacks `showModal`, follow the pattern the existing `Dialog` tests use (look in
`components/components.test.tsx` for how they open a `Dialog`) and apply it here.

- [ ] **Step 2: Run them to verify they fail**

Run: `pnpm --filter @tonearm/design exec vitest run src/components/sound.test.tsx`
Expected: FAIL (modules not found).

- [ ] **Step 3: Add `hideLabel` to fields**

In `Form.tsx`: add `hideLabel?: boolean | undefined;` to `FieldFrameProps`, `TextFieldProps`
and `SelectFieldProps` (doc: "Keeps the label for assistive tech only, e.g. in a table with
column headings."). In `FieldFrame`, use
`className={cx("ta-field__label", hideLabel && "ta-visually-hidden")}` on the `<label>` and
destructure `hideLabel`. Pass `hideLabel={hideLabel}` from `TextField` (destructure it so it
isn't spread onto the `<input>`) and from `SelectField`.

- [ ] **Step 4: Write the components**

`ui/packages/design/src/components/Segmented.tsx`:

```tsx
import { useId } from "react";
import { cx } from "../util";

export interface SegmentedOption<T extends string> {
  value: T;
  label: string;
}

export interface SegmentedProps<T extends string> {
  /** Accessible name of the group. */
  label: string;
  options: readonly SegmentedOption<T>[];
  value: T;
  onChange: (value: T) => void;
  disabled?: boolean;
  className?: string;
}

/** A few mutually exclusive choices side by side: a radio group that looks like a switch. */
export function Segmented<T extends string>({
  label,
  options,
  value,
  onChange,
  disabled,
  className,
}: SegmentedProps<T>) {
  const name = useId();
  return (
    <div role="radiogroup" aria-label={label} className={cx("ta-segmented", className)}>
      {options.map((o) => (
        <label key={o.value} className="ta-segmented__item" data-on={o.value === value || undefined}>
          <input
            type="radio"
            name={name}
            value={o.value}
            checked={o.value === value}
            disabled={disabled}
            onChange={() => onChange(o.value)}
          />
          {o.label}
        </label>
      ))}
    </div>
  );
}
```

`ui/packages/design/src/components/EqCurve.tsx`:

```tsx
import { useEffect, useRef, type PointerEvent } from "react";
import { curvePoints } from "../sound/response";
import { clampBand, type EqBand, type EqPreset } from "../sound/types";
import { cx } from "../util";

const W = 800;
const H = 220;
const F0 = 20;
const F1 = 20000;
const GRID_FREQS = [50, 100, 200, 500, 1000, 2000, 5000, 10000];
const x = (f: number) => (Math.log(f / F0) / Math.log(F1 / F0)) * W;
const freqAt = (px: number) => F0 * Math.pow(F1 / F0, Math.min(Math.max(px, 0), W) / W);

export interface EqCurveProps {
  preset: EqPreset;
  selected?: number | undefined;
  onSelect?: ((index: number) => void) | undefined;
  /** Makes the dots draggable: drag for frequency and gain, scroll on a dot for Q. */
  onBandChange?: ((index: number, band: EqBand) => void) | undefined;
  className?: string;
}

/**
 * The EQ's response from 20 Hz to 20 kHz with a dot per band. One image for assistive tech:
 * the sliders or the band table next to it carry the same values.
 */
export function EqCurve({ preset, selected, onSelect, onBandChange, className }: EqCurveProps) {
  const svg = useRef<SVGSVGElement>(null);
  const dragging = useRef<number | null>(null);
  const latest = useRef({ preset, onBandChange });
  latest.current = { preset, onBandChange };
  const interactive = onBandChange !== undefined;

  const points = curvePoints(preset);
  const peak = Math.max(
    0,
    ...points.map((p) => Math.abs(p.db)),
    ...preset.bands.map((b) => Math.abs(b.gainDb)),
  );
  const range = Math.max(12, Math.ceil(peak / 6) * 6);
  const y = (db: number) => ((range - db) / (2 * range)) * H;
  const dbAt = (py: number) => range - (Math.min(Math.max(py, 0), H) / H) * 2 * range;
  const line = points
    .map((p, i) => `${i ? "L" : "M"}${x(p.freq).toFixed(1)} ${y(p.db).toFixed(1)}`)
    .join("");

  // Scroll on a dot changes its Q; React's wheel listener is passive, so attach our own.
  useEffect(() => {
    const el = svg.current;
    if (!el || !interactive) return;
    const onWheel = (e: WheelEvent) => {
      const i = Number((e.target as Element).getAttribute("data-band"));
      const band = latest.current.preset.bands[i];
      if (!band) return;
      e.preventDefault();
      const q = Math.round(band.q * (e.deltaY < 0 ? 1.1 : 1 / 1.1) * 100) / 100;
      latest.current.onBandChange?.(i, clampBand({ ...band, q }));
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [interactive]);

  const move = (e: PointerEvent<SVGSVGElement>) => {
    const i = dragging.current;
    const band = i === null ? undefined : preset.bands[i];
    const r = svg.current?.getBoundingClientRect();
    if (i === null || !band || !onBandChange || !r || !r.width || !r.height) return;
    const px = ((e.clientX - r.left) / r.width) * W;
    const py = ((e.clientY - r.top) / r.height) * H;
    onBandChange(
      i,
      clampBand({ ...band, freqHz: Math.round(freqAt(px)), gainDb: Math.round(dbAt(py) * 10) / 10 }),
    );
  };
  const stop = () => {
    dragging.current = null;
  };

  return (
    <svg
      ref={svg}
      className={cx("ta-eq-curve", interactive && "ta-eq-curve--interactive", className)}
      viewBox={`0 0 ${W} ${H}`}
      role="img"
      aria-label="EQ curve"
      onPointerMove={move}
      onPointerUp={stop}
      onPointerCancel={stop}
    >
      {[range, range / 2, 0, -range / 2, -range].map((db) => (
        <g key={`db${db}`}>
          <line
            className={cx("ta-eq-curve__grid", db === 0 && "ta-eq-curve__grid--zero")}
            x1={0}
            x2={W}
            y1={y(db)}
            y2={y(db)}
          />
          <text className="ta-eq-curve__label" x={4} y={y(db) - 3}>
            {db > 0 ? `+${db}` : db}
          </text>
        </g>
      ))}
      {GRID_FREQS.map((f) => (
        <g key={`f${f}`}>
          <line className="ta-eq-curve__grid" x1={x(f)} x2={x(f)} y1={0} y2={H} />
          <text className="ta-eq-curve__label" x={x(f) + 3} y={H - 4}>
            {f >= 1000 ? `${f / 1000}k` : f}
          </text>
        </g>
      ))}
      <path className="ta-eq-curve__fill" d={`${line}L${W} ${y(0)}L0 ${y(0)}Z`} />
      <path className="ta-eq-curve__line" d={line} />
      {preset.bands.map((b, i) => (
        <circle
          key={`band${i}`}
          data-band={i}
          className="ta-eq-curve__dot"
          data-selected={i === selected || undefined}
          cx={x(b.freqHz)}
          cy={y(b.gainDb)}
          r={interactive ? 9 : 5}
          onPointerDown={
            interactive
              ? (e) => {
                  e.currentTarget.ownerSVGElement?.setPointerCapture?.(e.pointerId);
                  dragging.current = i;
                  onSelect?.(i);
                }
              : undefined
          }
        />
      ))}
    </svg>
  );
}
```

`ui/packages/design/src/components/GraphicEq.tsx`:

```tsx
import { useRef } from "react";
import { GRAPHIC_RANGE_DB, formatDb, formatHz, type EqPreset } from "../sound/types";

export interface GraphicEqProps {
  preset: EqPreset;
  onChange: (preset: EqPreset) => void;
}

/** Ten vertical sliders, ±12 dB in 0.5 dB steps. Double-click or double-tap resets one to 0. */
export function GraphicEq({ preset, onChange }: GraphicEqProps) {
  const lastTap = useRef(new Map<number, number>());
  const set = (i: number, gainDb: number) =>
    onChange({
      ...preset,
      bands: preset.bands.map((b, j) => (j === i ? { ...b, gainDb } : b)),
    });
  return (
    <div className="ta-graphic-eq" role="group" aria-label="Graphic EQ">
      {preset.bands.map((b, i) => (
        <div key={`band${b.freqHz}`} className="ta-graphic-eq__band">
          <span className="ta-graphic-eq__gain ta-data" aria-hidden="true">
            {formatDb(b.gainDb, false)}
          </span>
          <input
            type="range"
            className="ta-graphic-eq__slider"
            min={-GRAPHIC_RANGE_DB}
            max={GRAPHIC_RANGE_DB}
            step={0.5}
            value={b.gainDb}
            aria-label={formatHz(b.freqHz)}
            aria-valuetext={`${formatHz(b.freqHz)}, ${formatDb(b.gainDb)}`}
            onChange={(e) => set(i, Number(e.currentTarget.value))}
            onDoubleClick={() => set(i, 0)}
            onPointerUp={(e) => {
              if (e.pointerType !== "touch") return;
              const last = lastTap.current.get(i) ?? -Infinity;
              if (e.timeStamp - last < 300) set(i, 0);
              lastTap.current.set(i, e.timeStamp);
            }}
          />
          <span className="ta-graphic-eq__freq ta-data" aria-hidden="true">
            {formatHz(b.freqHz).replace(" Hz", "").replace(" kHz", "k")}
          </span>
        </div>
      ))}
    </div>
  );
}
```

`ui/packages/design/src/components/BandTable.tsx`:

```tsx
import { Plus, X } from "lucide-react";
import {
  BAND_KINDS,
  MAX_BANDS,
  clampBand,
  type BandKind,
  type EqBand,
  type EqPreset,
} from "../sound/types";
import { Button, IconButton } from "./Button";
import { SelectField, TextField } from "./Form";

export interface BandTableProps {
  preset: EqPreset;
  selected?: number | undefined;
  onSelect?: ((index: number) => void) | undefined;
  onChange: (preset: EqPreset) => void;
}

function NumberCell(props: { label: string; value: number; step: number; onCommit: (v: number) => void }) {
  const commit = (raw: string) => {
    const v = Number(raw);
    if (raw.trim() !== "" && Number.isFinite(v) && v !== props.value) props.onCommit(v);
  };
  return (
    <TextField
      // Remount when the value changes elsewhere (dragging a dot), so the field shows it.
      key={props.value}
      label={props.label}
      hideLabel
      type="number"
      inputMode="decimal"
      step={props.step}
      defaultValue={String(props.value)}
      className="ta-band-table__number"
      onBlur={(e) => commit(e.currentTarget.value)}
      onKeyDown={(e) => {
        if (e.key === "Enter") commit(e.currentTarget.value);
      }}
    />
  );
}

/** The parametric EQ as a table: type, frequency, gain and Q per band. */
export function BandTable({ preset, selected, onSelect, onChange }: BandTableProps) {
  const setBand = (i: number, patch: Partial<EqBand>) =>
    onChange({
      ...preset,
      bands: preset.bands.map((b, j) => (j === i ? clampBand({ ...b, ...patch }) : b)),
    });
  return (
    <div className="ta-band-table">
      <table>
        <thead>
          <tr>
            <th scope="col">#</th>
            <th scope="col">Type</th>
            <th scope="col">Frequency (Hz)</th>
            <th scope="col">Gain (dB)</th>
            <th scope="col">Q</th>
            <th scope="col">
              <span className="ta-visually-hidden">Remove</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {preset.bands.map((b, i) => (
            <tr
              key={`band${i}`}
              data-selected={i === selected || undefined}
              onFocus={() => onSelect?.(i)}
            >
              <td className="ta-data">{i + 1}</td>
              <td>
                <SelectField
                  label={`Band ${i + 1} type`}
                  hideLabel
                  value={b.kind}
                  options={[...BAND_KINDS]}
                  onChange={(e) => setBand(i, { kind: e.target.value as BandKind })}
                />
              </td>
              <td>
                <NumberCell label={`Band ${i + 1} frequency in Hz`} value={b.freqHz} step={1} onCommit={(freqHz) => setBand(i, { freqHz })} />
              </td>
              <td>
                <NumberCell label={`Band ${i + 1} gain in dB`} value={b.gainDb} step={0.1} onCommit={(gainDb) => setBand(i, { gainDb })} />
              </td>
              <td>
                <NumberCell label={`Band ${i + 1} Q`} value={b.q} step={0.01} onCommit={(q) => setBand(i, { q })} />
              </td>
              <td>
                <IconButton
                  label={`Remove band ${i + 1}`}
                  icon={<X size={16} />}
                  variant="ghost"
                  size="sm"
                  onClick={() => onChange({ ...preset, bands: preset.bands.filter((_, j) => j !== i) })}
                />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {preset.bands.length < MAX_BANDS && (
        <Button
          variant="glass"
          size="sm"
          icon={<Plus size={16} />}
          onClick={() =>
            onChange({ ...preset, bands: [...preset.bands, { kind: "peak", freqHz: 1000, gainDb: 0, q: 1 }] })
          }
        >
          Add band
        </Button>
      )}
    </div>
  );
}
```

`ui/packages/design/src/components/BandSheet.tsx`:

```tsx
import { useState } from "react";
import { Minus, Plus } from "lucide-react";
import {
  BAND_KINDS,
  MAX_BANDS,
  clampBand,
  formatDb,
  formatHz,
  type EqBand,
  type EqPreset,
} from "../sound/types";
import { Button, IconButton } from "./Button";
import { Dialog } from "./Dialog";
import { Segmented } from "./Segmented";

const SIXTH_OCTAVE = Math.pow(2, 1 / 6);
const kindLabel = (k: EqBand["kind"]) => BAND_KINDS.find((o) => o.value === k)?.label ?? k;

function Stepper(props: { label: string; value: string; onLower: () => void; onRaise: () => void }) {
  const name = props.label.toLowerCase();
  return (
    <div className="ta-stepper" role="group" aria-label={props.label}>
      <span className="ta-stepper__label">{props.label}</span>
      <IconButton label={`Lower ${name}`} icon={<Minus size={16} />} onClick={props.onLower} />
      <output className="ta-stepper__value ta-data">{props.value}</output>
      <IconButton label={`Raise ${name}`} icon={<Plus size={16} />} onClick={props.onRaise} />
    </div>
  );
}

export interface BandSheetProps {
  preset: EqPreset;
  onChange: (preset: EqPreset) => void;
}

/** Phones: the parametric bands as a list; a band opens a sheet with steppers. */
export function BandSheet({ preset, onChange }: BandSheetProps) {
  const [open, setOpen] = useState<number | null>(null);
  const band = open === null ? undefined : preset.bands[open];
  const setBand = (patch: Partial<EqBand>) => {
    if (open === null || !band) return;
    onChange({
      ...preset,
      bands: preset.bands.map((b, j) => (j === open ? clampBand({ ...b, ...patch }) : b)),
    });
  };
  const round = (v: number, step: number) => Math.round(v / step) * step;
  return (
    <div className="ta-band-sheet">
      <ul className="ta-band-sheet__list" aria-label="Bands">
        {preset.bands.map((b, i) => (
          <li key={`band${i}`}>
            <button
              type="button"
              className="ta-band-sheet__row"
              aria-label={`${i + 1} · ${kindLabel(b.kind)} · ${formatHz(b.freqHz)} · ${formatDb(b.gainDb)}`}
              onClick={() => setOpen(i)}
            >
              <span className="ta-data">{i + 1}</span>
              <span>{kindLabel(b.kind)}</span>
              <span className="ta-data">{formatHz(b.freqHz)}</span>
              <span className="ta-data">{formatDb(b.gainDb)}</span>
            </button>
          </li>
        ))}
      </ul>
      {preset.bands.length < MAX_BANDS && (
        <Button
          variant="glass"
          size="sm"
          icon={<Plus size={16} />}
          onClick={() => {
            onChange({ ...preset, bands: [...preset.bands, { kind: "peak", freqHz: 1000, gainDb: 0, q: 1 }] });
            setOpen(preset.bands.length);
          }}
        >
          Add band
        </Button>
      )}
      <Dialog
        open={band !== undefined}
        onClose={() => setOpen(null)}
        title={`Band ${(open ?? 0) + 1}`}
        variant="sheet"
        actions={
          <>
            <Button
              variant="ghost"
              onClick={() => {
                onChange({ ...preset, bands: preset.bands.filter((_, j) => j !== open) });
                setOpen(null);
              }}
            >
              Remove band
            </Button>
            <Button variant="primary" onClick={() => setOpen(null)}>
              Done
            </Button>
          </>
        }
      >
        {band && (
          <div className="ta-band-sheet__edit">
            <Segmented label="Type" options={BAND_KINDS} value={band.kind} onChange={(kind) => setBand({ kind })} />
            <Stepper
              label="Frequency"
              value={formatHz(band.freqHz)}
              onLower={() => setBand({ freqHz: Math.round(band.freqHz / SIXTH_OCTAVE) })}
              onRaise={() => setBand({ freqHz: Math.round(band.freqHz * SIXTH_OCTAVE) })}
            />
            <Stepper
              label="Gain"
              value={formatDb(band.gainDb)}
              onLower={() => setBand({ gainDb: round(band.gainDb - 0.5, 0.1) })}
              onRaise={() => setBand({ gainDb: round(band.gainDb + 0.5, 0.1) })}
            />
            <Stepper
              label="Q"
              value={band.q.toFixed(2)}
              onLower={() => setBand({ q: round(band.q - 0.1, 0.01) })}
              onRaise={() => setBand({ q: round(band.q + 0.1, 0.01) })}
            />
          </div>
        )}
      </Dialog>
    </div>
  );
}
```

`round(-2.6 + 0.5, 0.1)` gives `-2.1` (floating noise removed), which the test expects. If
`toBe(-2.1)` still fails on float noise, use
`Number((Math.round(v / step) * step).toFixed(2))` in `round`.

Append to `styles/components.css`:

```css
/* ---------- Sound: EQ, crossfeed, crossfade ---------- */

.ta-segmented {
  display: inline-flex;
  flex-wrap: wrap;
  gap: 2px;
  padding: 3px;
  border-radius: var(--ta-radius-pill);
  background: var(--ta-color-base-well);
}
.ta-segmented__item {
  position: relative;
  cursor: pointer;
  padding: var(--ta-space-1) var(--ta-space-3);
  border-radius: var(--ta-radius-pill);
  color: var(--ta-color-text-secondary);
  font-size: var(--ta-font-size-small);
  transition:
    background-color var(--ta-motion-duration-fast) var(--ta-motion-easing-standard),
    color var(--ta-motion-duration-fast) var(--ta-motion-easing-standard);
}
.ta-segmented__item[data-on] {
  background: var(--ta-color-line-strong);
  color: var(--ta-color-text-primary);
}
.ta-segmented__item input {
  position: absolute;
  inset: 0;
  margin: 0;
  opacity: 0;
  cursor: inherit;
}
.ta-segmented__item:has(input:focus-visible) {
  outline: 2px solid var(--ta-color-accent-default);
  outline-offset: 2px;
}
.ta-segmented__item:has(input:disabled) {
  cursor: default;
  color: var(--ta-color-text-disabled);
}

.ta-eq-curve {
  display: block;
  inline-size: 100%;
  block-size: auto;
  touch-action: none;
}
.ta-eq-curve__grid {
  stroke: var(--ta-color-line-hairline);
}
.ta-eq-curve__grid--zero {
  stroke: var(--ta-color-line-strong);
}
.ta-eq-curve__label {
  fill: var(--ta-color-text-tertiary);
  font-family: var(--ta-font-family-mono);
  font-size: 10px;
}
.ta-eq-curve__line {
  fill: none;
  stroke: var(--ta-color-text-primary);
  stroke-width: 2;
}
.ta-eq-curve__fill {
  fill: color-mix(in srgb, var(--ta-color-text-primary) 8%, transparent);
}
.ta-eq-curve__dot {
  fill: var(--ta-color-base-plinth);
  stroke: var(--ta-color-text-primary);
  stroke-width: 2;
}
.ta-eq-curve--interactive .ta-eq-curve__dot {
  cursor: grab;
}
.ta-eq-curve__dot[data-selected] {
  stroke: var(--ta-color-accent-default);
}

.ta-graphic-eq {
  display: grid;
  grid-template-columns: repeat(10, minmax(0, 1fr));
  gap: var(--ta-space-1);
  justify-items: center;
}
.ta-graphic-eq__band {
  display: grid;
  justify-items: center;
  gap: var(--ta-space-1);
}
.ta-graphic-eq__slider {
  writing-mode: vertical-lr;
  direction: rtl;
  inline-size: var(--ta-layout-touch-target);
  block-size: 9rem;
  accent-color: var(--ta-color-text-primary);
}
.ta-graphic-eq__gain,
.ta-graphic-eq__freq {
  font-size: var(--ta-font-size-micro);
  color: var(--ta-color-text-secondary);
}

.ta-band-table table {
  inline-size: 100%;
  border-collapse: collapse;
}
.ta-band-table th {
  text-align: start;
  font-size: var(--ta-font-size-small);
  font-weight: var(--ta-font-weight-medium);
  color: var(--ta-color-text-tertiary);
  padding: var(--ta-space-1) var(--ta-space-2);
}
.ta-band-table td {
  padding: var(--ta-space-1) var(--ta-space-2);
  border-block-start: 1px solid var(--ta-color-line-hairline);
}
.ta-band-table tr[data-selected] td:first-child {
  color: var(--ta-color-accent-strong);
}
.ta-band-table__number .ta-input {
  inline-size: 7ch;
}
.ta-band-table > .ta-button {
  margin-block-start: var(--ta-space-3);
}

.ta-band-sheet__list {
  display: grid;
  gap: var(--ta-space-1);
  margin: 0 0 var(--ta-space-3);
  padding: 0;
  list-style: none;
}
.ta-band-sheet__row {
  display: grid;
  grid-template-columns: 2ch 1fr auto auto;
  gap: var(--ta-space-3);
  inline-size: 100%;
  min-block-size: var(--ta-layout-touch-target);
  align-items: center;
  padding: var(--ta-space-2) var(--ta-space-3);
  border: 0;
  border-radius: var(--ta-radius-sm);
  background: var(--ta-color-base-well);
  color: var(--ta-color-text-primary);
  text-align: start;
}
.ta-band-sheet__edit {
  display: grid;
  gap: var(--ta-space-4);
}
.ta-stepper {
  display: grid;
  grid-template-columns: 1fr auto 9ch auto;
  align-items: center;
  gap: var(--ta-space-2);
}
.ta-stepper__value {
  text-align: center;
}
```

Use the real class names of `Button` (check `Button.tsx` for its root class; replace
`.ta-button` if it differs). Add to `index.ts`:

```ts
export * from "./components/Segmented";
export * from "./components/EqCurve";
export * from "./components/GraphicEq";
export * from "./components/BandTable";
export * from "./components/BandSheet";
```

- [ ] **Step 5: Run the tests**

Run: `pnpm --filter @tonearm/design test`
Expected: all PASS.

- [ ] **Step 6: Lint and commit**

Run: `pnpm exec prettier --write ui/packages/design/src/components ui/packages/design/src/styles/components.css ui/packages/design/src/index.ts && pnpm lint && pnpm --filter @tonearm/design typecheck`

```bash
git add ui/packages/design/src
git commit -m "feat(design): EQ curve, graphic sliders, band table and band sheet

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 9: EQ editor, Sound card and crossfade setting

**Files:**
- Create: `ui/packages/design/src/components/EqEditor.tsx`, `SoundCard.tsx`,
  `CrossfadeSetting.tsx`
- Modify: `ui/packages/design/src/components/sound.test.tsx`,
  `ui/packages/design/src/styles/components.css`, `ui/packages/design/src/index.ts`,
  `ui/packages/design/gallery/main.tsx`

**Interfaces:**
- Consumes: Tasks 7–8.
- Produces:
  - `EqEditor({ preset, builtin, compact?, bypass, onBypass, onChange, onSaveAs, onImport, onExport })`
    - `onChange(preset)` on every edit of a user preset
    - `onSaveAs(preset)` with a new id and name (Save as, editing a built-in, converting)
  - `SoundCard({ outputName, builtins, presets, value, onChange, onEdit, modified, unavailable? })`
  - `CrossfadeSetting({ value, onChange })`

- [ ] **Step 1: Write the failing tests**

Append to `components/sound.test.tsx` (add the imports at the top):

```tsx
import { CrossfadeSetting } from "./CrossfadeSetting";
import { EqEditor } from "./EqEditor";
import { SoundCard } from "./SoundCard";

describe("EQ editor", () => {
  const props = {
    bypass: false,
    onBypass: vi.fn(),
    onImport: vi.fn(),
    onExport: vi.fn(),
  };

  it("opens graphic presets with sliders and parametric ones with the table", () => {
    render(<EqEditor {...props} preset={flatGraphic("G")} builtin={false} onChange={vi.fn()} onSaveAs={vi.fn()} />);
    expect(screen.getByRole("radio", { name: "Graphic" })).toHaveProperty("checked", true);
    expect(screen.getAllByRole("slider")).toHaveLength(11); // ten bands and the preamp
    cleanup();
    render(<EqEditor {...props} preset={parametric} builtin={false} onChange={vi.fn()} onSaveAs={vi.fn()} />);
    expect(screen.getByRole("table")).toBeTruthy();
  });

  it("asks before converting a parametric preset to ten bands, and saves a copy", () => {
    const onSaveAs = vi.fn();
    render(<EqEditor {...props} preset={parametric} builtin={false} onChange={vi.fn()} onSaveAs={onSaveAs} />);
    fireEvent.click(screen.getByRole("radio", { name: "Graphic" }));
    expect(screen.getByText("The curve will be approximated. The original preset stays as it is.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Convert" }));
    expect(onSaveAs.mock.calls[0]?.[0].graphic).toBe(true);
    expect(onSaveAs.mock.calls[0]?.[0].name).toBe("P (10 bands)");
  });

  it("asks for a name before changing a built-in preset", () => {
    const onChange = vi.fn();
    const onSaveAs = vi.fn();
    render(<EqEditor {...props} preset={flatGraphic("Flat")} builtin onChange={onChange} onSaveAs={onSaveAs} />);
    fireEvent.change(screen.getByRole("slider", { name: "1 kHz" }), { target: { value: "3" } });
    expect(onChange).not.toHaveBeenCalled();
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Mine" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    const saved = onSaveAs.mock.calls[0]?.[0];
    expect(saved.name).toBe("Mine");
    expect(saved.bands[5].gainDb).toBe(3);
    expect(saved.id).toMatch(/^user:/);
  });

  it("shows the preamp that is applied after auto headroom", () => {
    const boosted = flatGraphic("B");
    boosted.bands[0] = { ...boosted.bands[0]!, gainDb: 6 };
    render(<EqEditor {...props} preset={boosted} builtin={false} onChange={vi.fn()} onSaveAs={vi.fn()} />);
    expect(screen.getByText(/^Applied: −\d\.\d dB$/)).toBeTruthy();
  });
});

describe("Sound card and crossfade", () => {
  it("picks a preset and crossfeed for the output", () => {
    const onChange = vi.fn();
    render(
      <SoundCard
        outputName="USB DAC"
        builtins={[flatGraphic("Flat")]}
        presets={[parametric]}
        value={{ preset: null, bypass: false, crossfeed: "off" }}
        onChange={onChange}
        onEdit={vi.fn()}
        modified={false}
      />,
    );
    expect(screen.getByRole("heading", { name: "Sound on USB DAC" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Edit" })).toHaveProperty("disabled", true);
    fireEvent.click(screen.getByRole("radio", { name: "Medium" }));
    expect(onChange).toHaveBeenCalledWith({ preset: null, bypass: false, crossfeed: "medium" });
    expect(screen.queryByText("Modified")).toBeNull();
  });

  it("says when the settings don't apply", () => {
    render(
      <SoundCard
        outputName="USB DAC"
        builtins={[]}
        presets={[]}
        value={{ preset: null, bypass: false, crossfeed: "light" }}
        onChange={vi.fn()}
        onEdit={vi.fn()}
        modified
        unavailable="Not applied while casting"
      />,
    );
    expect(screen.getByText("Not applied while casting")).toBeTruthy();
    expect(screen.getByText("Modified")).toBeTruthy();
  });

  it("crossfade shows its length only when on", () => {
    const onChange = vi.fn();
    const { rerender } = render(
      <CrossfadeSetting value={{ enabled: false, seconds: 6 }} onChange={onChange} />,
    );
    expect(screen.queryByRole("slider")).toBeNull();
    fireEvent.click(screen.getByRole("checkbox", { name: /Crossfade between tracks/ }));
    expect(onChange).toHaveBeenCalledWith({ enabled: true, seconds: 6 });
    rerender(<CrossfadeSetting value={{ enabled: true, seconds: 6 }} onChange={onChange} />);
    const slider = screen.getByRole("slider", { name: "Crossfade length" });
    expect(slider.getAttribute("aria-valuetext")).toBe("6 seconds");
    expect(slider.getAttribute("min")).toBe("1");
    expect(slider.getAttribute("max")).toBe("15");
  });
});
```

Use the existing `Dialog` test pattern (see Task 8, Step 1) if dialog content isn't found.

- [ ] **Step 2: Run them to verify they fail**

Run: `pnpm --filter @tonearm/design exec vitest run src/components/sound.test.tsx`
Expected: FAIL (modules not found).

- [ ] **Step 3: Write the components**

`ui/packages/design/src/components/EqEditor.tsx`:

```tsx
import { useRef, useState } from "react";
import { Download, Upload } from "lucide-react";
import { toGraphic } from "../sound/graphic";
import { effectivePreampDb } from "../sound/response";
import { clampPreamp, formatDb, newPresetId, type EqPreset } from "../sound/types";
import { cx } from "../util";
import { BandSheet } from "./BandSheet";
import { BandTable } from "./BandTable";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { EqCurve } from "./EqCurve";
import { Checkbox, TextField } from "./Form";
import { GraphicEq } from "./GraphicEq";
import { Segmented } from "./Segmented";
import { Slider } from "./Slider";

type Mode = "graphic" | "parametric";
const MODES = [
  { value: "graphic", label: "Graphic" },
  { value: "parametric", label: "Parametric" },
] as const;

export interface EqEditorProps {
  preset: EqPreset;
  /** Built-in presets can't change; editing one asks for a name and saves a copy. */
  builtin: boolean;
  /** Phones: a band list with steppers instead of the table, and no dragging. */
  compact?: boolean;
  bypass: boolean;
  onBypass: (bypass: boolean) => void;
  /** Every edit of a user preset, as it happens. */
  onChange: (preset: EqPreset) => void;
  /** A new preset (new id and name) to save and select. */
  onSaveAs: (preset: EqPreset) => void;
  onImport: (file: File) => void;
  onExport: () => void;
}

export function EqEditor(props: EqEditorProps) {
  const { preset, builtin, compact = false } = props;
  const [mode, setMode] = useState<Mode>(preset.graphic ? "graphic" : "parametric");
  const [converting, setConverting] = useState(false);
  const [naming, setNaming] = useState<EqPreset | null>(null);
  const [name, setName] = useState("");
  const [selected, setSelected] = useState<number>();
  const file = useRef<HTMLInputElement>(null);

  const askName = (pending: EqPreset) => {
    setName(builtin ? `${preset.name} (my version)` : `${preset.name} copy`);
    setNaming(pending);
  };
  const edit = (next: EqPreset) => (builtin ? askName(next) : props.onChange(next));
  const switchMode = (m: Mode) => {
    if (m === "graphic" && !preset.graphic) setConverting(true);
    else setMode(m);
  };
  const applied = effectivePreampDb(preset);

  return (
    <div className={cx("ta-eq-editor", compact && "ta-eq-editor--compact")}>
      <div className="ta-eq-editor__bar">
        <Segmented label="Editor" options={MODES} value={mode} onChange={switchMode} />
        <div className="ta-eq-editor__actions">
          <Button variant="glass" size="sm" icon={<Upload size={16} />} onClick={() => file.current?.click()}>
            Import…
          </Button>
          <Button variant="glass" size="sm" icon={<Download size={16} />} onClick={props.onExport}>
            Export…
          </Button>
          <Button variant="glass" size="sm" onClick={() => askName(preset)}>
            Save as…
          </Button>
        </div>
        <input
          ref={file}
          type="file"
          accept=".txt,text/plain"
          hidden
          onChange={(e) => {
            const f = e.currentTarget.files?.[0];
            if (f) props.onImport(f);
            e.currentTarget.value = "";
          }}
        />
      </div>
      <EqCurve
        preset={preset}
        selected={selected}
        onSelect={setSelected}
        onBandChange={
          !compact && mode === "parametric"
            ? (i, band) => edit({ ...preset, bands: preset.bands.map((b, j) => (j === i ? band : b)) })
            : undefined
        }
      />
      {mode === "graphic" ? (
        <GraphicEq preset={preset} onChange={edit} />
      ) : compact ? (
        <BandSheet preset={preset} onChange={edit} />
      ) : (
        <BandTable preset={preset} selected={selected} onSelect={setSelected} onChange={edit} />
      )}
      <div className="ta-eq-editor__preamp">
        <span className="ta-field__label" aria-hidden="true">
          Preamp
        </span>
        <Slider
          label="Preamp"
          min={-24}
          max={24}
          step={0.5}
          value={preset.preampDb}
          valueText={formatDb(preset.preampDb)}
          onChange={(v) => edit({ ...preset, preampDb: clampPreamp(v) })}
        />
        <span className="ta-data">{formatDb(preset.preampDb)}</span>
        <Checkbox
          label="Auto headroom"
          hint="Lowers the preamp by the largest boost, so boosts can't clip."
          checked={preset.autoHeadroom}
          onChange={(e) => edit({ ...preset, autoHeadroom: e.currentTarget.checked })}
        />
        <span className="ta-secondary ta-data">Applied: {formatDb(applied)}</span>
      </div>
      <div className="ta-eq-editor__footer">
        <Button
          variant="ghost"
          size="sm"
          onClick={() =>
            edit({ ...preset, preampDb: 0, bands: preset.bands.map((b) => ({ ...b, gainDb: 0 })) })
          }
        >
          Reset to flat
        </Button>
        <Checkbox label="Bypass" checked={props.bypass} onChange={(e) => props.onBypass(e.currentTarget.checked)} />
      </div>

      <Dialog
        open={converting}
        onClose={() => setConverting(false)}
        title="Convert to 10 bands?"
        actions={
          <>
            <Button variant="ghost" onClick={() => setConverting(false)}>
              Cancel
            </Button>
            <Button
              variant="primary"
              onClick={() => {
                props.onSaveAs(toGraphic(preset));
                setMode("graphic");
                setConverting(false);
              }}
            >
              Convert
            </Button>
          </>
        }
      >
        <p>The curve will be approximated. The original preset stays as it is.</p>
      </Dialog>

      <Dialog
        open={naming !== null}
        onClose={() => setNaming(null)}
        title="Save preset"
        actions={
          <>
            <Button variant="ghost" onClick={() => setNaming(null)}>
              Cancel
            </Button>
            <Button
              variant="primary"
              disabled={name.trim() === ""}
              onClick={() => {
                if (naming) props.onSaveAs({ ...naming, id: newPresetId(), name: name.trim() });
                setNaming(null);
              }}
            >
              Save
            </Button>
          </>
        }
      >
        {builtin && <p className="ta-secondary">Built-in presets stay as they are. Save your changes under a new name.</p>}
        <TextField label="Name" value={name} onChange={(e) => setName(e.currentTarget.value)} />
      </Dialog>
    </div>
  );
}
```

`ui/packages/design/src/components/SoundCard.tsx`:

```tsx
import { useId } from "react";
import { CROSSFEED_LEVELS, type EqPreset, type OutputSound } from "../sound/types";
import { Button } from "./Button";
import { SelectField } from "./Form";
import { Glass } from "./Glass";
import { Segmented } from "./Segmented";

export interface SoundCardProps {
  outputName: string;
  builtins: EqPreset[];
  presets: EqPreset[];
  value: OutputSound;
  onChange: (value: OutputSound) => void;
  onEdit: () => void;
  /** True when this output's settings change the sound. */
  modified: boolean;
  /** Why the settings don't apply right now, e.g. "Not applied while casting". */
  unavailable?: string | null | undefined;
}

/** EQ and crossfeed for one output, on the Output screen. */
export function SoundCard(props: SoundCardProps) {
  const titleId = useId();
  const options = [
    { value: "", label: "None" },
    ...props.builtins.map((p) => ({ value: p.id, label: p.name })),
    ...props.presets.map((p) => ({ value: p.id, label: p.name })),
  ];
  return (
    <Glass as="section" className="ta-sound-card" aria-labelledby={titleId}>
      <div className="ta-sound-card__head">
        <h2 id={titleId} className="ta-title">
          Sound on {props.outputName}
        </h2>
        {props.modified && <span className="ta-sound-card__state">Modified</span>}
      </div>
      {props.unavailable && <p className="ta-secondary">{props.unavailable}</p>}
      <div className="ta-sound-card__eq">
        <SelectField
          label="EQ"
          value={props.value.preset ?? ""}
          options={options}
          onChange={(e) => props.onChange({ ...props.value, preset: e.target.value || null })}
        />
        <Button variant="glass" disabled={props.value.preset === null} onClick={props.onEdit}>
          Edit
        </Button>
      </div>
      <div className="ta-sound-card__crossfeed">
        <span className="ta-field__label" aria-hidden="true">
          Crossfeed
        </span>
        <Segmented
          label="Crossfeed"
          options={CROSSFEED_LEVELS}
          value={props.value.crossfeed}
          onChange={(crossfeed) => props.onChange({ ...props.value, crossfeed })}
        />
        <p className="ta-field__hint">
          For headphones: blends a little of each channel into the other, so the music sounds less
          like it's inside your head.
        </p>
      </div>
    </Glass>
  );
}
```

`ui/packages/design/src/components/CrossfadeSetting.tsx`:

```tsx
import type { Crossfade } from "../sound/types";
import { Checkbox } from "./Form";
import { Slider } from "./Slider";

export interface CrossfadeSettingProps {
  value: Crossfade;
  onChange: (value: Crossfade) => void;
}

/** Settings → Playback: crossfade on or off, and its length. */
export function CrossfadeSetting({ value, onChange }: CrossfadeSettingProps) {
  return (
    <div className="ta-crossfade">
      <Checkbox
        label="Crossfade between tracks"
        hint="Only between tracks that play on their own. Never within an album, or between tracks in different formats."
        checked={value.enabled}
        onChange={(e) => onChange({ ...value, enabled: e.currentTarget.checked })}
      />
      {value.enabled && (
        <div className="ta-crossfade__length">
          <Slider
            label="Crossfade length"
            min={1}
            max={15}
            step={1}
            value={value.seconds}
            valueText={`${value.seconds} seconds`}
            onChange={(seconds) => onChange({ ...value, seconds })}
          />
          <span className="ta-data">{value.seconds} s</span>
        </div>
      )}
    </div>
  );
}
```

Append to `styles/components.css`:

```css
.ta-eq-editor {
  display: grid;
  gap: var(--ta-space-4);
}
.ta-eq-editor__bar,
.ta-eq-editor__actions,
.ta-eq-editor__footer {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--ta-space-2);
}
.ta-eq-editor__bar {
  justify-content: space-between;
}
.ta-eq-editor__footer {
  justify-content: space-between;
}
.ta-eq-editor__preamp {
  display: grid;
  grid-template-columns: auto 1fr 8ch;
  align-items: center;
  gap: var(--ta-space-2) var(--ta-space-3);
}
.ta-eq-editor__preamp > .ta-check,
.ta-eq-editor__preamp > .ta-secondary {
  grid-column: 1 / -1;
}
.ta-eq-editor--compact .ta-eq-editor__actions {
  inline-size: 100%;
}

.ta-sound-card {
  display: grid;
  gap: var(--ta-space-4);
  padding: var(--ta-space-5);
}
.ta-sound-card__head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--ta-space-3);
}
.ta-sound-card__state {
  font-size: var(--ta-font-size-small);
  color: var(--ta-color-text-secondary);
}
.ta-sound-card__eq {
  display: flex;
  align-items: flex-end;
  gap: var(--ta-space-3);
}
.ta-sound-card__eq > .ta-field {
  flex: 1;
}
.ta-sound-card__crossfeed {
  display: grid;
  gap: var(--ta-space-2);
  justify-items: start;
}

.ta-crossfade {
  display: grid;
  gap: var(--ta-space-3);
}
.ta-crossfade__length {
  display: grid;
  grid-template-columns: 1fr 5ch;
  align-items: center;
  gap: var(--ta-space-3);
}
```

Use the real root class of `Checkbox` (check `Form.tsx`; replace `.ta-check` if it differs).

Add to `index.ts`:

```ts
export * from "./components/EqEditor";
export * from "./components/SoundCard";
export * from "./components/CrossfadeSetting";
```

In `gallery/main.tsx`, add a "Sound" section after the Mobile section: a `SoundCard` and an
`EqEditor` (desktop) side by side, a narrow `EqEditor compact` inside a `.g-frame--phone`, and
a `CrossfadeSetting`, all backed by `useState` (start with `flatGraphic("My EQ")` and a copy of
the parametric example from the tests). `onImport` reads `await file.text()` and runs
`parseApo`; `onExport` logs `exportApo(preset)`.

- [ ] **Step 4: Run the tests**

Run: `pnpm --filter @tonearm/design test`
Expected: all PASS.

- [ ] **Step 5: Check it in the gallery**

Run: `pnpm --filter @tonearm/design dev --port 5199` and open the Sound section. Check:
dragging a dot moves the curve, the graphic sliders are vertical, the phone frame shows the band
list and the sheet, both themes are readable. Stop the server afterwards.

- [ ] **Step 6: Lint and commit**

Run: `pnpm exec prettier --write ui/packages/design/src ui/packages/design/gallery && pnpm lint && pnpm --filter @tonearm/design typecheck && pnpm --filter @tonearm/design build`

```bash
git add ui/packages/design
git commit -m "feat(design): EQ editor, Sound card and crossfade setting

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 10: App screens

**Files:**
- Create: `apps/tonearm-app/src/sound.ts`, `apps/tonearm-app/src/sound.test.tsx`
- Modify: `apps/tonearm-app/src/bridge.ts`, `apps/tonearm-app/src/screens.tsx`,
  `apps/tonearm-app/src/Settings.tsx`, `apps/tonearm-app/src/TonearmApp.tsx`

**Interfaces:**
- Consumes: Task 6 commands; Tasks 7–9 components and model.
- Produces:
  - `sound` in `bridge.ts`: `get()`, `set(store, save)`, `export(name, text)`
  - `useSound()` → `{ store, builtins, notice, update(store, save) }`
  - `isDsd(path: SignalPath)`, `soundModified(store, builtins, outputId)`
  - `SoundSection({ outputId, outputName, casting, dsd, compact })` in `screens.tsx`
  - `CrossfadeSection()` in `screens.tsx`, rendered by `Settings` through a new `playback` prop

- [ ] **Step 1: Write the failing tests**

`apps/tonearm-app/src/sound.test.tsx`:

```tsx
import { describe, expect, it } from "vitest";
import { flatGraphic, type SignalPath, type SoundStore } from "@tonearm/design";
import { isDsd, soundModified } from "./sound";

const builtins = [flatGraphic("Flat"), { ...flatGraphic("Bass"), id: "builtin:bass" }];
builtins[1]!.bands[0] = { ...builtins[1]!.bands[0]!, gainDb: 6 };

describe("sound helpers", () => {
  it("says when an output's settings change the sound", () => {
    const store: SoundStore = {
      presets: [],
      outputs: {
        flat: { preset: builtins[0]!.id, bypass: false, crossfeed: "off" },
        bass: { preset: "builtin:bass", bypass: false, crossfeed: "off" },
        bypassed: { preset: "builtin:bass", bypass: true, crossfeed: "off" },
        xf: { preset: null, bypass: false, crossfeed: "light" },
      },
      crossfade: { enabled: false, seconds: 6 },
    };
    expect(soundModified(store, builtins, "flat")).toBe(false);
    expect(soundModified(store, builtins, "bass")).toBe(true);
    expect(soundModified(store, builtins, "bypassed")).toBe(false);
    expect(soundModified(store, builtins, "xf")).toBe(true);
    expect(soundModified(store, builtins, "unknown")).toBe(false);
  });

  it("recognises DSD playback from the Signal Path", () => {
    const path = (encoding: string) =>
      ({
        stages: [
          {
            kind: "source",
            status: "bitPerfect",
            summary: "",
            output: { sampleRate: 2822400, bitDepth: 1, channels: 2, encoding },
            properties: [],
            notes: [],
          },
        ],
      }) as unknown as SignalPath;
    expect(isDsd(path("dsd"))).toBe(true);
    expect(isDsd(path("dop"))).toBe(true);
    expect(isDsd(path("pcmInt"))).toBe(false);
  });
});
```

Also add to the existing bridge tests (`bridge.test.ts`) a check that queue payloads carry
`albumId`; if `queueTracks` isn't exported, export it for the test:

```ts
it("sends each track's album with the queue", () => {
  const track = { id: 1, fileName: "a.flac", startMs: 0, endMs: null, album: { id: 7, name: "A" } };
  expect(queueTracks([track as never], false)).toEqual([
    { id: 1, fileName: "a.flac", startMs: 0, endMs: null, albumId: 7 },
  ]);
});
```

- [ ] **Step 2: Run them to verify they fail**

Run: `pnpm --filter @tonearm/app exec vitest run src/sound.test.tsx src/bridge.test.ts`
Expected: FAIL.

- [ ] **Step 3: Bridge and helpers**

In `bridge.ts`:

1. `queueTracks` (export it) adds the album id:

```ts
export function queueTracks(tracks: Track[], withMetadata: boolean) {
  return withMetadata
    ? tracks.map((t) => ({ ...t, albumId: t.album.id }))
    : tracks.map(({ id, fileName, startMs, endMs, album }) => ({
        id,
        fileName,
        startMs,
        endMs,
        albumId: album.id,
      }));
}
```

2. The sound commands:

```ts
export interface SoundView {
  store: SoundStore;
  builtins: EqPreset[];
  notice: string | null;
}

export const sound = {
  get: () => invoke<SoundView>("sound_get"),
  /** Applies now; writes the file when `save` is set. */
  set: (store: SoundStore, save: boolean) => invoke<undefined>("sound_set", { store, save }),
  /** Desktop: the saved file's path. Android: null (the share sheet opened). */
  export: (name: string, text: string) => invoke<string | null>("sound_export", { name, text }),
};
```

(import `EqPreset`, `SoundStore` types from `@tonearm/design`).

`apps/tonearm-app/src/sound.ts`:

```ts
import { useCallback, useEffect, useState } from "react";
import {
  isFlat,
  outputSound,
  type EqPreset,
  type SignalPath,
  type SoundStore,
} from "@tonearm/design";
import { inTauri, sound, type SoundView } from "./bridge";

/** True while DSD or DoP plays; the sound chain never touches it. */
export function isDsd(path: SignalPath): boolean {
  return path.stages.some(
    (s) => s.kind === "source" && (s.output?.encoding === "dsd" || s.output?.encoding === "dop"),
  );
}

/** True when this output's EQ or crossfeed changes the sound. */
export function soundModified(store: SoundStore, builtins: EqPreset[], outputId: string): boolean {
  const o = outputSound(store, outputId);
  const preset = [...builtins, ...store.presets].find((p) => p.id === o.preset);
  return o.crossfeed !== "off" || (!o.bypass && preset !== undefined && !isFlat(preset));
}

/** Sound settings from the app, with an update that applies (and optionally saves) them. */
export function useSound() {
  const [view, setView] = useState<SoundView | null>(null);
  useEffect(() => {
    if (!inTauri()) return;
    let active = true;
    void sound.get().then((v) => {
      if (active) setView(v);
    });
    return () => {
      active = false;
    };
  }, []);
  const update = useCallback((store: SoundStore, save: boolean) => {
    setView((v) => (v ? { ...v, store } : v));
    void sound.set(store, save);
  }, []);
  return { store: view?.store ?? null, builtins: view?.builtins ?? [], notice: view?.notice ?? null, update };
}
```

- [ ] **Step 4: Output screen and Settings**

In `screens.tsx` add:

```tsx
/** EQ and crossfeed for the selected output, and the editor. */
export function SoundSection({
  outputId,
  outputName,
  casting,
  dsd,
  compact,
}: {
  outputId: string;
  outputName: string;
  casting: boolean;
  dsd: boolean;
  compact: boolean;
}) {
  const { store, builtins, notice, update } = useSound();
  const [editing, setEditing] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  if (!store) return null;
  const value = outputSound(store, outputId);
  const all = [...builtins, ...store.presets];
  const preset = all.find((p) => p.id === value.preset);
  const setOutput = (next: OutputSound, save = true) =>
    update({ ...store, outputs: { ...store.outputs, [outputId]: next } }, save);
  const savePreset = (p: EqPreset, save: boolean) =>
    update(
      {
        ...store,
        presets: store.presets.some((q) => q.id === p.id)
          ? store.presets.map((q) => (q.id === p.id ? p : q))
          : [...store.presets, p],
        outputs: { ...store.outputs, [outputId]: { ...value, preset: p.id } },
      },
      save,
    );
  return (
    <>
      {(notice ?? message) && <p className="ta-secondary app-measure">{message ?? notice}</p>}
      <SoundCard
        outputName={outputName}
        builtins={builtins}
        presets={store.presets}
        value={value}
        onChange={(v) => setOutput(v)}
        onEdit={() => setEditing(true)}
        modified={soundModified(store, builtins, outputId)}
        unavailable={casting ? "Not applied while casting" : dsd ? "Not applied to DSD" : null}
      />
      <Dialog
        open={editing && preset !== undefined}
        onClose={() => {
          setEditing(false);
          update(store, true);
        }}
        title={preset?.name ?? "EQ"}
        variant={compact ? "sheet" : "dialog"}
        className="app-eq-dialog"
      >
        {preset && (
          <EqEditor
            preset={preset}
            builtin={preset.id.startsWith("builtin:")}
            compact={compact}
            bypass={value.bypass}
            onBypass={(bypass) => setOutput({ ...value, bypass })}
            onChange={(p) => savePreset(p, false)}
            onSaveAs={(p) => savePreset(p, true)}
            onImport={(file) =>
              void file.text().then((text) => {
                try {
                  const { preset: imported, skipped } = parseApo(text, file.name.replace(/\.txt$/i, ""));
                  savePreset(imported, true);
                  setMessage(skippedNotice(skipped));
                } catch (e) {
                  setMessage(e instanceof ApoError ? e.message : errorText(e));
                }
              })
            }
            onExport={() =>
              void sound
                .export(preset.name, exportApo(preset))
                .then((path) => setMessage(path ? `Saved to ${path}` : null))
                .catch((e: unknown) => setMessage(errorText(e)))
            }
          />
        )}
      </Dialog>
    </>
  );
}

/** Settings → Playback. */
export function CrossfadeSection() {
  const { store, update } = useSound();
  if (!store) return null;
  return (
    <Glass as="section" className="app-playback-settings" aria-labelledby="playback-title">
      <h2 id="playback-title" className="ta-title">
        Playback
      </h2>
      <CrossfadeSetting value={store.crossfade} onChange={(crossfade) => update({ ...store, crossfade }, true)} />
    </Glass>
  );
}
```

Imports for `screens.tsx`: `useState` (already there), and from `@tonearm/design`:
`ApoError, CrossfadeSetting, Dialog, EqEditor, Glass, SoundCard, exportApo, outputSound, parseApo, skippedNotice, type EqPreset, type OutputSound`
(skip names already imported); from `./bridge`: `sound`; from `./sound`: `soundModified, useSound`.

In `OutputList`: add the props `dsd?: boolean` and `compact?: boolean`, and render after the
`<ul className="app-devices" …>` list (before the Android settings / rate limit):

```tsx
      {list && list.selected !== "silent" && (
        <SoundSection
          outputId={list.selected}
          outputName={list.devices.find((d) => d.id === list.selected)?.name ?? list.selected}
          casting={Boolean(castRoute?.target)}
          dsd={dsd}
          compact={android || compact}
        />
      )}
```

Pass `dsd` (and `compact` where the screen is narrow) through `DevicesScreen` and `OutputHub`
the same way they pass `android`. In `TonearmApp.tsx` compute
`const dsd = isDsd(p.signalPath);` and pass `dsd={dsd}` to `DevicesScreen`, `OutputHub` and the
`OutputList` in the Output device sheet; pass `compact={narrow}` to the sheet's `OutputList`.

In `Settings.tsx`, add a `playback?: ReactNode` prop (doc: "Crossfade.") rendered first in the
second `app-stack`, and in `TonearmApp.tsx` pass `playback={<CrossfadeSection />}`.

In `app.css`, give the editor dialog room on desktop:

```css
.app-eq-dialog {
  inline-size: min(56rem, 100%);
}
```

- [ ] **Step 5: Run all UI checks**

Run: `pnpm lint && pnpm typecheck && pnpm test && pnpm build`
Expected: all PASS. Fix any screen test that asserted the old `queueTracks` payload or the old
`Settings` layout.

- [ ] **Step 6: Commit**

```bash
git add apps/tonearm-app/src
git commit -m "feat(app): EQ and crossfeed on the Output screen, crossfade in Settings

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 11: Docs, checklist and a full check

**Files:**
- Modify: `docs/PLAN.md`, `docs/testing/manual-checklist.md` (patch method)

- [ ] **Step 1: PLAN.md**

Find the roadmap line for EQ / crossfeed / crossfade in `docs/PLAN.md` (or the closest
playback-features list) and mark it done, linking the spec. Keep the file's existing format.

- [ ] **Step 2: Manual checklist (without the user's uncommitted hunks)**

```bash
F=docs/testing/manual-checklist.md
S=/tmp/claude-sound   # any scratch folder outside the repo
mkdir -p "$S" && git show HEAD:$F > "$S/head.md" && cp "$S/head.md" "$S/new.md"
```

Append this section to `$S/new.md` (and the same text to the working file `$F`):

```markdown
## EQ, crossfeed and crossfade

- [ ] On a USB DAC in exclusive mode, choose Bass boost: the bass is louder, the Signal Path
      shows Modified with "EQ: Bass boost … · Dither to 24-bit". Choose None: it returns to
      Bit-perfect.
- [ ] Drag a graphic slider and a parametric dot while music plays: the change is heard within a
      moment and there are no clicks.
- [ ] Import an AutoEQ `ParametricEQ.txt` for your headphones; skipped filters are listed. Export
      it: on desktop a file appears in Downloads, on Android the share sheet opens.
- [ ] Crossfeed Light, Medium and Strong on headphones: the stereo image narrows step by step;
      mono recordings sound the same as with Off.
- [ ] Switch between two outputs with different EQ: each output keeps its own sound.
- [ ] On Android with system output and with USB exclusive: EQ and crossfeed are heard; battery
      use over ten minutes stays close to playback without them.
- [ ] Crossfade 6 s on a shuffled playlist: tracks fade into each other at a steady level. Within
      one album, tracks join without a fade. A 44.1 kHz track followed by a 96 kHz one changes
      over without a fade. Pressing Next cuts straight to the next track.
- [ ] DSD playback: the Sound card says "Not applied to DSD" and the Signal Path stays as before.
- [ ] While casting: the Sound card says "Not applied while casting".
```

```bash
diff -u --label a/$F --label b/$F "$S/head.md" "$S/new.md" > "$S/sound.patch"
git apply --cached "$S/sound.patch"
git diff --cached --stat   # only your lines in the checklist
```

- [ ] **Step 3: Full check**

Run:

```bash
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
pnpm lint && pnpm typecheck && pnpm test && pnpm build
```

Expected: all PASS.

- [ ] **Step 4: Commit and push**

```bash
git add docs/PLAN.md
git commit -m "docs: EQ, crossfeed and crossfade checklist and plan status

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
git push
```
