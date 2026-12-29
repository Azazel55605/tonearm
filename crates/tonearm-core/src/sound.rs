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
            Self::Light => Some((650.0, 9.5)),
            Self::Medium => Some((700.0, 6.0)),
            Self::Strong => Some((700.0, 4.5)),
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

/// Upper bound, never a request to synthesize missing music channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SpeakerLayout {
    #[default]
    Auto,
    Stereo,
    Surround51,
    Surround71,
}

impl SpeakerLayout {
    pub fn limit(self) -> u8 {
        match self {
            Self::Stereo => 2,
            Self::Surround51 => 6,
            Self::Auto | Self::Surround71 => 8,
        }
    }

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "Serde passes a field reference"
    )]
    fn automatic(&self) -> bool {
        *self == Self::Auto
    }
}

/// What one output does to the sound.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputSound {
    #[serde(default, skip_serializing_if = "SpeakerLayout::automatic")]
    pub channels: SpeakerLayout,
    /// Preset id, or `None` for no EQ.
    pub preset: Option<String>,
    #[serde(default)]
    pub bypass: bool,
    #[serde(default)]
    pub crossfeed: Crossfeed,
}

/// Fading from one track into the next. A playback setting, the same for every output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Crossfade {
    pub enabled: bool,
    /// Fixed length, or the maximum and fallback when using smart fades.
    pub seconds: u32,
    /// Let compatible transitions use a shorter, beat-aligned overlap.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub smart: bool,
}

impl Default for Crossfade {
    fn default() -> Self {
        Self {
            enabled: false,
            seconds: 6,
            smart: false,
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
    #[serde(default)]
    pub normalization: crate::loudness::Normalization,
}

/// What the engine applies for the current output.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SoundSettings {
    pub channels: SpeakerLayout,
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
        let filters: Vec<_> = self.bands.iter().map(|b| b.coefficients(rate)).collect();
        let mut peak = 0.0_f64;
        for k in 0..=120_u32 {
            let f = (20.0 * 2f64.powf(f64::from(k) / 12.0)).min(20_000.0);
            if f >= nyquist {
                break;
            }
            peak = peak.max(filters.iter().map(|k| k.magnitude_db(f, rate)).sum());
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
        self.normalization = self.normalization.clamped();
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
            channels: o.channels,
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
        graphic(
            "bass-boost",
            "Bass boost",
            [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ),
        graphic(
            "treble-boost",
            "Treble boost",
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0],
        ),
        graphic(
            "loudness",
            "Loudness",
            [6.0, 5.0, 3.0, 1.0, 0.0, 0.0, 0.0, 1.0, 3.0, 4.0],
        ),
        graphic(
            "vocal",
            "Vocal",
            [-2.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 2.0, 0.0, -1.0],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(kind: BandKind, freq_hz: f64, gain_db: f64, q: f64) -> Band {
        Band {
            kind,
            freq_hz,
            gain_db,
            q,
        }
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
        let manual = EqPreset {
            auto_headroom: false,
            preamp_db: -2.0,
            ..preset.clone()
        };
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
        let quieter = EqPreset {
            preamp_db: -3.0,
            auto_headroom: false,
            ..flat.clone()
        };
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
        assert_eq!(
            usb.eq.as_ref().map(|p| p.name.as_str()),
            Some("Headphone correction")
        );
        assert_eq!(usb.crossfeed, Crossfeed::Medium);
        assert_eq!(usb.channels, SpeakerLayout::Auto);
        let id = "pw:node:speakers";
        store.outputs.get_mut(id).unwrap().channels = SpeakerLayout::Surround71;
        let json = serde_json::to_value(store).unwrap();
        assert_eq!(json["outputs"][id]["channels"], "surround71");
        let store: SoundStore = serde_json::from_value(json).unwrap();
        assert_eq!(store.resolve(id).channels, SpeakerLayout::Surround71);
        assert_eq!(store.resolve("hw:CARD=DAC"), usb);
        let speakers = store.resolve("pw:node:speakers");
        assert_eq!(
            speakers.eq.as_ref().map(|p| p.id.as_str()),
            Some("builtin:bass-boost")
        );
        assert_eq!(store.resolve("bypassed").eq, None);
        assert_eq!(store.resolve("unknown"), SoundSettings::default());
        assert_eq!(store.crossfade.seconds_if_enabled(), Some(8));
        assert!(!store.crossfade.smart);
        assert!(
            serde_json::to_value(store.crossfade)
                .unwrap()
                .get("smart")
                .is_none()
        );
        let smart = Crossfade {
            smart: true,
            ..store.crossfade
        };
        let json = serde_json::to_value(smart).unwrap();
        assert_eq!(json["smart"], true);
        assert_eq!(serde_json::from_value::<Crossfade>(json).unwrap(), smart);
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
}
