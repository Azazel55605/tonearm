//! Shared post-output and receiver meter for cover glow and lighting.
#![allow(clippy::cast_precision_loss)]
/// Bass is energy below this.
const BASS_HZ: f32 = 150.0;
/// Loudness and bass map −60…0 dBFS RMS to 0…1.
const RANGE_DB: f32 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlowReading {
    pub loudness: f32,
    pub bass: f32,
    /// Kicks and beats, when this meter was made `with_beats`.
    pub pulse: Option<crate::pulse::Pulse>,
}

/// Two one-pole low-passes kept across frames, so bass is continuous.
#[derive(Debug, Clone, Default)]
pub struct Glow {
    low: [[f32; 2]; 2],
    beats: Option<Box<crate::pulse::Beats>>,
    track_beats: bool,
}

fn level(sum_sq: f32, n: usize) -> f32 {
    if n == 0 || sum_sq <= 0.0 {
        return 0.0;
    }
    let db = 10.0 * (sum_sq / n as f32).log10();
    ((db + RANGE_DB) / RANGE_DB).clamp(0.0, 1.0)
}

impl Glow {
    /// Also reports kicks and beats, for lighting. Feed consecutive audio.
    #[must_use]
    pub fn with_beats() -> Self {
        Self {
            track_beats: true,
            ..Self::default()
        }
    }

    pub fn measure(&mut self, rate: u32, left: &[f32], right: &[f32]) -> GlowReading {
        let n = left.len().min(right.len());
        let a = 1.0 - (-std::f32::consts::TAU * BASS_HZ / rate as f32).exp();
        let (mut all, mut low) = (0.0_f32, 0.0_f32);
        for (samples, stages) in [left, right].into_iter().zip(&mut self.low) {
            for &sample in &samples[..n] {
                all += sample * sample;
                stages[0] += (sample - stages[0]) * a;
                stages[1] += (stages[0] - stages[1]) * a;
                low += stages[1] * stages[1];
            }
        }
        let pulse = if self.track_beats {
            let beats = match &mut self.beats {
                Some(b) if b.rate() == rate => b,
                slot => slot.insert(Box::new(crate::pulse::Beats::new(rate))),
            };
            Some(beats.feed(&left[..n], &right[..n]))
        } else {
            None
        };
        GlowReading {
            loudness: level(all, n * 2),
            bass: level(low, n * 2),
            pulse,
        }
    }
}
