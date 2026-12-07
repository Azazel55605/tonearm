//! Signal Path: a structured, per-stage report of what happens to audio between
//! the source file and the output device.
//!
//! Every stage records a [`StageStatus`] and, for each property it cares about,
//! both the *configured* value (what the user or application asked for) and the
//! *reported* value (what the OS, driver or device says it is actually doing).
//! When the two disagree, or a value cannot be read back, the UI shows it.
//!
//! The JSON shape produced by these types is part of the public API. The UI
//! type-checks against `fixtures/signal-path.example.json`, which a test in
//! this module keeps in sync.

use serde::{Deserialize, Serialize};

/// The fixed order of stages in a Signal Path report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StageKind {
    /// The file or stream as stored (container, codec, native format).
    Source,
    /// How the bytes travel to the player: local disk, HTTP stream, cast session.
    Transport,
    /// Decoding to PCM (or DSD/DoP framing).
    Decoder,
    /// Optional processing: resampling, ReplayGain, EQ, volume, channel mixing.
    Processing,
    /// The audio API and device the samples are handed to.
    Output,
}

impl StageKind {
    /// All stages in signal order.
    pub const ALL: [StageKind; 5] = [
        StageKind::Source,
        StageKind::Transport,
        StageKind::Decoder,
        StageKind::Processing,
        StageKind::Output,
    ];
}

/// Whether a stage passes audio through unchanged.
///
/// Variants are ordered from best to worst, so the worst status of a set of
/// stages is simply their maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StageStatus {
    /// Samples leave this stage exactly as they entered it.
    BitPerfect,
    /// The stage cannot confirm what happens (e.g. the OS does not report it).
    Unknown,
    /// Samples are deliberately changed (resampling, volume, EQ, dither…).
    Modified,
    /// Something is wrong: a mismatch, an error, or a fallback the user did not ask for.
    Problem,
}

/// How samples are encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SampleEncoding {
    /// Signed integer PCM.
    PcmInt,
    /// IEEE float PCM.
    PcmFloat,
    /// Native DSD (1-bit).
    Dsd,
    /// DSD over PCM (DoP) framing.
    Dop,
}

/// A concrete audio format at some point in the chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioFormat {
    /// Sample rate in Hz (for DSD: the 1-bit rate, e.g. 2 822 400 for DSD64).
    pub sample_rate: u32,
    /// Significant bits per sample (1 for DSD).
    pub bit_depth: u8,
    /// Number of channels.
    pub channels: u16,
    /// Sample encoding.
    pub encoding: SampleEncoding,
}

/// One property of a stage, with the configured and reported value side by side.
///
/// Values are display strings so stages can report anything (device names,
/// buffer sizes, API modes) without growing the schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageProperty {
    /// Stable machine key, e.g. `"sampleRate"`, `"exclusiveMode"`.
    pub key: String,
    /// What the user or application asked for, if anything.
    pub configured: Option<String>,
    /// What the OS, driver or device reports, if it can be read back.
    pub reported: Option<String>,
}

impl StageProperty {
    /// Creates a property with both values.
    pub fn new(
        key: impl Into<String>,
        configured: Option<impl Into<String>>,
        reported: Option<impl Into<String>>,
    ) -> Self {
        Self {
            key: key.into(),
            configured: configured.map(Into::into),
            reported: reported.map(Into::into),
        }
    }

    /// True when both values are present and differ.
    pub fn is_mismatch(&self) -> bool {
        matches!((&self.configured, &self.reported), (Some(c), Some(r)) if c != r)
    }
}

/// One stage of the Signal Path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stage {
    /// Which stage this is.
    pub kind: StageKind,
    /// The stage's verdict.
    pub status: StageStatus,
    /// Short human-readable summary, e.g. `"FLAC 24-bit / 96 kHz"`.
    pub summary: String,
    /// Format entering the stage, if known.
    pub input: Option<AudioFormat>,
    /// Format leaving the stage, if known.
    pub output: Option<AudioFormat>,
    /// Configured vs reported properties.
    pub properties: Vec<StageProperty>,
    /// Plain-language explanations shown when the status is not `BitPerfect`.
    pub notes: Vec<String>,
}

impl Stage {
    /// Creates a stage with no formats, properties or notes.
    pub fn new(kind: StageKind, status: StageStatus, summary: impl Into<String>) -> Self {
        Self {
            kind,
            status,
            summary: summary.into(),
            input: None,
            output: None,
            properties: Vec::new(),
            notes: Vec::new(),
        }
    }

    /// The status this stage is *allowed* to claim given its own data:
    /// a stage whose output format differs from its input, or whose reported
    /// values contradict its configured ones, cannot be `BitPerfect`.
    pub fn effective_status(&self) -> StageStatus {
        let format_changed = matches!((self.input, self.output), (Some(i), Some(o)) if i != o);
        let mismatch = self.properties.iter().any(StageProperty::is_mismatch);
        match self.status {
            StageStatus::BitPerfect if mismatch => StageStatus::Problem,
            StageStatus::BitPerfect if format_changed => StageStatus::Modified,
            s => s,
        }
    }
}

/// A complete Signal Path report.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalPath {
    /// Stages in signal order. A stage may be absent if it does not apply.
    pub stages: Vec<Stage>,
}

impl SignalPath {
    /// The overall verdict: the worst effective status of any stage, or
    /// `Unknown` for an empty report.
    pub fn overall(&self) -> StageStatus {
        self.stages
            .iter()
            .map(Stage::effective_status)
            .max()
            .unwrap_or(StageStatus::Unknown)
    }

    /// True when stages appear in signal order without duplicates.
    pub fn is_well_ordered(&self) -> bool {
        self.stages.windows(2).all(|w| w[0].kind < w[1].kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm(rate: u32, bits: u8) -> AudioFormat {
        AudioFormat {
            sample_rate: rate,
            bit_depth: bits,
            channels: 2,
            encoding: SampleEncoding::PcmInt,
        }
    }

    fn stage(kind: StageKind, status: StageStatus) -> Stage {
        Stage::new(kind, status, "test")
    }

    #[test]
    fn empty_path_is_unknown() {
        assert_eq!(SignalPath::default().overall(), StageStatus::Unknown);
    }

    #[test]
    fn overall_is_worst_stage() {
        let path = SignalPath {
            stages: vec![
                stage(StageKind::Source, StageStatus::BitPerfect),
                stage(StageKind::Decoder, StageStatus::Modified),
                stage(StageKind::Output, StageStatus::Unknown),
            ],
        };
        assert_eq!(path.overall(), StageStatus::Modified);
    }

    #[test]
    fn all_bit_perfect_is_bit_perfect() {
        let path = SignalPath {
            stages: StageKind::ALL
                .iter()
                .map(|k| stage(*k, StageStatus::BitPerfect))
                .collect(),
        };
        assert_eq!(path.overall(), StageStatus::BitPerfect);
        assert!(path.is_well_ordered());
    }

    #[test]
    fn format_change_downgrades_bit_perfect_claim() {
        let mut s = stage(StageKind::Processing, StageStatus::BitPerfect);
        s.input = Some(pcm(44_100, 16));
        s.output = Some(pcm(48_000, 24));
        assert_eq!(s.effective_status(), StageStatus::Modified);
    }

    #[test]
    fn reported_mismatch_is_a_problem() {
        let mut s = stage(StageKind::Output, StageStatus::BitPerfect);
        s.properties.push(StageProperty::new(
            "sampleRate",
            Some("96000"),
            Some("48000"),
        ));
        assert_eq!(s.effective_status(), StageStatus::Problem);
    }

    #[test]
    fn missing_reported_value_is_not_a_mismatch() {
        let p = StageProperty::new("exclusiveMode", Some("on"), None::<String>);
        assert!(!p.is_mismatch());
    }

    #[test]
    fn out_of_order_stages_are_detected() {
        let path = SignalPath {
            stages: vec![
                stage(StageKind::Output, StageStatus::BitPerfect),
                stage(StageKind::Source, StageStatus::BitPerfect),
            ],
        };
        assert!(!path.is_well_ordered());
    }

    /// The UI type-checks against this fixture; keep both sides in sync.
    #[test]
    fn example_fixture_round_trips() {
        let json = include_str!("../../../fixtures/signal-path.example.json");
        let path: SignalPath = serde_json::from_str(json).expect("fixture parses");
        assert!(path.is_well_ordered());
        assert_eq!(path.overall(), StageStatus::Modified);
        let back = serde_json::to_value(&path).unwrap();
        let orig: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(
            back, orig,
            "fixture must match the serialized shape exactly"
        );
    }
}
