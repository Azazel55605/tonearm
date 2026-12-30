//! Bounded analysis of the start and end of a PCM track. Times are relative
//! to the *track*, including for cuts within a CUE file. A plan selects an
//! overlap without trimming either track or changing its playback rate.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
mod music;
mod planner;
mod profile;
mod rhythm;

use music::Music;
pub use planner::plan;
pub use profile::Profile;
use serde::{Deserialize, Serialize};

/// The mixer allows at most 15 s. Keep extra context for estimating the pulse.
pub const EDGE_MS: u64 = 32_000;
pub const ENERGY_STEP_MS: u64 = 100;

/// One cached pair of analysis windows. Suitable for both device and server music.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    pub duration_ms: u64,
    pub intro: Edge,
    pub outro: Edge,
}

/// Confidence values are in 0..=1. Absolute beat times avoid extrapolating
/// a grid across tempo changes or a long, unmeasured middle section.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    pub start_ms: u64,
    pub end_ms: u64,
    /// End of a quiet intro, or start of a quiet outro, on the track clock.
    pub boundary_ms: u64,
    pub bpm: Option<u16>,
    pub key: Option<String>,
    pub key_confidence: f32,
    pub beat_confidence: f32,
    pub downbeat_confidence: f32,
    pub beats_ms: Vec<u64>,
    pub downbeats_ms: Vec<u64>,
    /// RMS in 100 ms bins starting at `start_ms`. 0..=255 spans −60..0 dBFS.
    pub energy: Vec<u8>,
}

/// Start mixing the incoming track from zero at this outgoing position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Transition {
    pub length_ms: u32,
    pub start_ms: u64,
    pub confidence: f32,
    pub downbeat: bool,
}

/// Only feed this on a background decode worker.
pub struct Analyzer {
    rate: u32,
    duration_ms: u64,
    frame: u64,
    edge_frames: u64,
    head_frames: u64,
    tail_start: u64,
    head: Music,
    head_chroma: Option<[f32; 12]>,
    tail: Option<Music>,
}

impl std::fmt::Debug for Analyzer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Analyzer")
            .field("rate", &self.rate)
            .field("duration_ms", &self.duration_ms)
            .field("frame", &self.frame)
            .finish_non_exhaustive()
    }
}

impl Analyzer {
    /// Feed the complete track, or seek over the middle between windows.
    pub fn new(rate: u32, duration_ms: u64) -> Self {
        let rate = rate.clamp(8_000, 768_000);
        let edge_frames = EDGE_MS * u64::from(rate) / 1000;
        Self {
            rate,
            duration_ms,
            frame: 0,
            edge_frames,
            head_frames: edge_frames,
            tail_start: duration_ms
                .saturating_sub(EDGE_MS)
                .saturating_mul(u64::from(rate))
                / 1000,
            head: Music::new(rate),
            head_chroma: None,
            tail: (duration_ms > EDGE_MS).then(|| Music::new(rate)),
        }
    }

    /// Also measure a bounded profile over every decoded frame.
    pub fn with_summary(rate: u32, duration_ms: u64) -> Self {
        let mut this = Self::new(rate, duration_ms);
        this.head_frames = u64::MAX;
        this.head.summary = Some(profile::Summary::new());
        this
    }

    pub fn profile(&self) -> Option<Profile> {
        self.head.profile()
    }

    pub fn estimates(&self) -> (Option<u16>, Option<String>) {
        self.head.estimates()
    }

    /// Seek over an unmeasured middle section after consuming the intro.
    /// The frame number is relative to the beginning of this track.
    pub fn seek_to(&mut self, frame: u64) {
        self.frame = frame;
    }

    /// Add one normalized PCM frame's largest absolute sample and channel mean.
    pub fn add(&mut self, peak: f32, mono: f32) {
        let i = self.frame;
        self.frame = i.saturating_add(1);
        let peak = if peak.is_finite() {
            peak.abs().min(4.)
        } else {
            0.
        };
        let mono = if mono.is_finite() {
            mono.clamp(-4., 4.)
        } else {
            0.
        };
        if i < self.head_frames {
            if i == self.edge_frames {
                self.head_chroma = Some(self.head.chroma);
            }
            self.head.add(peak, mono);
        }
        if i >= self.tail_start
            && i - self.tail_start < self.edge_frames
            && let Some(tail) = self.tail.as_mut()
        {
            tail.add(peak, mono);
        }
    }

    /// Finish on the decode worker. No FFT or tempo analysis is needed at playback.
    pub fn finish(self) -> Analysis {
        let head_chroma = self.head_chroma.unwrap_or(self.head.chroma);
        let tail = self.tail.as_ref().unwrap_or(&self.head);
        Analysis {
            duration_ms: self.duration_ms,
            intro: self
                .head
                .edge(0, self.duration_ms.min(EDGE_MS), &head_chroma, false),
            outro: tail.edge(
                self.duration_ms.saturating_sub(EDGE_MS),
                self.duration_ms,
                &tail.chroma,
                true,
            ),
        }
    }
}

#[cfg(test)]
mod tests;
