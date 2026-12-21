//! Gain decisions shared by the PCM engine, direct relays and hosted receivers.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub enum NormalizationMode {
    #[default]
    Off,
    Track,
    Album,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub enum GainSource {
    #[default]
    Measured,
    ReplayGain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Normalization {
    pub mode: NormalizationMode,
    pub source: GainSource,
    pub target_lufs: i16,
    pub peak_protection: bool,
}

impl Default for Normalization {
    fn default() -> Self {
        Self {
            mode: NormalizationMode::Off,
            source: GainSource::Measured,
            target_lufs: -18,
            peak_protection: true,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(default, rename_all = "camelCase")]
pub struct ReplayGain {
    pub track_gain: Option<f64>,
    pub album_gain: Option<f64>,
    /// Linear peak ratios from tags.
    pub track_peak: Option<f64>,
    pub album_peak: Option<f64>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(default, rename_all = "camelCase")]
pub struct Loudness {
    pub track_lufs: Option<f64>,
    pub track_peak_db: Option<f64>,
    pub album_lufs: Option<f64>,
    pub album_peak_db: Option<f64>,
}

/// Integer millidecibels give range requests and cache keys a stable representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppliedGain {
    pub mode: NormalizationMode,
    pub source: GainSource,
    pub gain_milli_db: i32,
    pub peak_limited: bool,
}

impl AppliedGain {
    #[must_use]
    pub fn db(self) -> f64 {
        f64::from(self.gain_milli_db) / 1000.0
    }

    #[must_use]
    pub fn linear(self) -> f64 {
        10_f64.powf(self.db() / 20.0)
    }

    #[must_use]
    pub fn summary(self) -> String {
        let kind = if self.mode == NormalizationMode::Album {
            "album"
        } else {
            "track"
        };
        let source = if self.source == GainSource::Measured {
            "measured"
        } else {
            "ReplayGain"
        };
        let limit = if self.peak_limited {
            ", peak protected"
        } else {
            ""
        };
        format!(
            "Normalization: {:+.2} dB ({kind}, {source}{limit})",
            self.db()
        )
    }
}

impl Normalization {
    #[must_use]
    pub fn clamped(mut self) -> Self {
        self.target_lufs = self.target_lufs.clamp(-23, -10);
        self
    }

    #[must_use]
    pub fn enabled(self) -> bool {
        self.mode != NormalizationMode::Off
    }

    /// Prefer the requested scope over the requested source. Album playback
    /// uses one peak for the entire release, preserving its internal dynamics.
    #[must_use]
    pub fn resolve(
        self,
        measured: Loudness,
        tags: ReplayGain,
        album_run: bool,
    ) -> Option<AppliedGain> {
        use NormalizationMode::{Album, Auto, Track};
        if !self.enabled() {
            return None;
        }
        let album = self.mode == Album || (self.mode == Auto && album_run);
        if album
            && let Some(level) = self.level(
                Album,
                measured.album_lufs,
                measured.album_peak_db,
                tags.album_gain,
                tags.album_peak,
            )
        {
            return level;
        }
        self.level(
            Track,
            measured.track_lufs,
            measured.track_peak_db,
            tags.track_gain,
            tags.track_peak,
        )
        .flatten()
    }

    // Some(None) means a valid unity-gain album. Do not fall back to track gain.
    #[allow(clippy::option_option, clippy::cast_possible_truncation)]
    fn level(
        self,
        mode: NormalizationMode,
        lufs: Option<f64>,
        true_peak: Option<f64>,
        tag: Option<f64>,
        sample_peak: Option<f64>,
    ) -> Option<Option<AppliedGain>> {
        let target = f64::from(self.clamped().target_lufs);
        let measured = lufs
            .filter(|l| (-100.0..=30.0).contains(l))
            .map(|l| (GainSource::Measured, target - l));
        // ReplayGain 2.0 references -18 LUFS. A tagged gain is a delta in dB.
        let tagged = tag
            .filter(|g| g.is_finite())
            .map(|g| (GainSource::ReplayGain, g + target + 18.0));
        let (source, requested) = match self.source {
            GainSource::Measured => measured.or(tagged),
            GainSource::ReplayGain => tagged.or(measured),
        }?;
        let peak = true_peak
            .filter(|p| p.is_finite())
            .into_iter()
            .chain(
                sample_peak
                    .filter(|p| p.is_finite() && *p > 0.0)
                    .map(|p| 20.0 * p.log10()),
            )
            .reduce(f64::max);
        let gain = requested.clamp(-80.0, 12.0);
        // No peak information means no positive gain with protection enabled.
        let safe = if self.peak_protection {
            gain.min(peak.map_or(0.0, |p| -1.0 - p))
        } else {
            gain
        };
        let gain_milli_db = (safe.max(-80.0) * 1000.0).round() as i32;
        Some((gain_milli_db != 0).then_some(AppliedGain {
            mode,
            source,
            gain_milli_db,
            peak_limited: safe < gain,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_and_unsafe_levels_do_not_create_unbounded_boost() {
        let mut settings = Normalization {
            mode: NormalizationMode::Album,
            ..Normalization::default()
        };
        let mut tags = ReplayGain {
            track_gain: Some(50.),
            ..ReplayGain::default()
        };
        assert_eq!(settings.resolve(Loudness::default(), tags, false), None);
        tags.track_peak = Some(0.5);
        let limited = settings.resolve(Loudness::default(), tags, false).unwrap();
        assert_eq!(limited.mode, NormalizationMode::Track);
        assert!(limited.peak_limited);
        assert_eq!(limited.gain_milli_db, 5021);
        settings.peak_protection = false;
        assert_eq!(
            settings
                .resolve(Loudness::default(), tags, false)
                .unwrap()
                .gain_milli_db,
            12000
        );
        tags.track_gain = Some(f64::NAN);
        assert!(settings.resolve(Loudness::default(), tags, false).is_none());
    }

    #[test]
    fn scope_source_and_peak_protection() {
        let tags = ReplayGain {
            track_gain: Some(-7.0),
            album_gain: Some(-4.0),
            ..Default::default()
        };
        let levels = Loudness {
            track_lufs: Some(-24.0),
            track_peak_db: Some(-3.0),
            ..Default::default()
        };
        let mut n = Normalization::default();
        assert_eq!(n.resolve(levels, tags, true), None);
        n.mode = NormalizationMode::Auto;
        let track = n.resolve(levels, tags, false).unwrap();
        assert!(track.peak_limited);
        assert_eq!(track.gain_milli_db, 2000);
        let album = n.resolve(levels, tags, true).unwrap();
        assert_eq!(album.source, GainSource::ReplayGain);
        assert_eq!(album.gain_milli_db, -4000);
        n.source = GainSource::ReplayGain;
        n.target_lufs = -16;
        assert_eq!(n.resolve(levels, tags, false).unwrap().gain_milli_db, -5000);
        n.mode = NormalizationMode::Album;
        let unity = ReplayGain {
            album_gain: Some(-2.0),
            ..tags
        };
        assert_eq!(n.resolve(levels, unity, false), None);
        assert_eq!(
            n.resolve(
                Loudness::default(),
                ReplayGain {
                    track_gain: Some(9.0),
                    ..Default::default()
                },
                false
            ),
            None
        );
        n.peak_protection = false;
        assert_eq!(
            n.resolve(levels, ReplayGain::default(), false)
                .unwrap()
                .gain_milli_db,
            8000
        );
    }
}
