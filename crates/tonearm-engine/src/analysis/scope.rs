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

/// Keep the display span plus one period of a 20 Hz tone for the trigger search.
pub fn frames_needed(rate: u32) -> usize {
    ((SCOPE_SECS + 0.050) * rate as f32).ceil() as usize + 1
}

/// L and R over 20 ms, starting at the last rising zero crossing that leaves room for 20 ms.
#[must_use]
pub fn scope(w: &Window) -> (Vec<f32>, Vec<f32>) {
    let span = ((w.rate as f32 * SCOPE_SECS) as usize)
        .max(1)
        .min(w.left.len());
    if span == 0 {
        return (vec![0.0; SCOPE_POINTS], vec![0.0; SCOPE_POINTS]);
    }
    let latest = w.left.len() - span;
    // Prefer the left trigger, but still lock onto a right-only recording.
    let crossing = |ch: &[f32]| {
        (1..=latest)
            .rev()
            .find(|&i| ch[i - 1] < 0.0 && ch[i] >= 0.0)
            .map(|i| (i - 1, -ch[i - 1] / (ch[i] - ch[i - 1])))
    };
    let (start, fraction) = crossing(&w.left)
        .or_else(|| crossing(&w.right))
        .unwrap_or((latest, 0.0));
    let pick = |ch: &[f32]| {
        (0..SCOPE_POINTS)
            .map(|k| {
                let offset = k as f32 * (span - 1) as f32 / (SCOPE_POINTS - 1) as f32 + fraction;
                let i = start + offset as usize;
                let next = ch.get(i + 1).copied().unwrap_or(ch[i]);
                (ch[i] + (next - ch[i]) * offset.fract()).clamp(-1.0, 1.0)
            })
            .collect()
    };
    (pick(&w.left), pick(&w.right))
}

/// Up to [`STEREO_PAIRS`] L, R pairs from the newest audio, interleaved.
#[must_use]
pub fn stereo(w: &Window) -> Vec<f32> {
    let n = w.left.len().min(STEREO_PAIRS);
    let start = w.left.len() - n;
    (start..w.left.len())
        .flat_map(|i| [w.left[i].clamp(-1.0, 1.0), w.right[i].clamp(-1.0, 1.0)])
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlowReading {
    pub loudness: f32,
    pub bass: f32,
}

/// Two one-pole low-passes kept across frames, so bass is continuous.
#[derive(Debug, Clone, Default)]
pub struct Glow {
    low: [[f32; 2]; 2],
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
        for (samples, stages) in [&w.left, &w.right].into_iter().zip(&mut self.low) {
            for &sample in &samples[start..] {
                all += sample * sample;
                stages[0] += (sample - stages[0]) * a;
                stages[1] += (stages[0] - stages[1]) * a;
                low += stages[1] * stages[1];
            }
        }
        GlowReading {
            loudness: level(all, n * 2),
            bass: level(low, n * 2),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, freq: f32, frames: usize, phase: f32) -> Vec<f32> {
        (0..frames)
            .map(|i| (std::f32::consts::TAU * freq * i as f32 / rate as f32 + phase).sin())
            .collect()
    }

    #[test]
    fn the_waveform_starts_on_a_rising_zero_crossing() {
        for phase in [0.3, 1.9, 4.0] {
            let s = sine(48_000, 200.0, 4800, phase);
            let (l, _) = scope(&Window {
                rate: 48_000,
                left: s.clone(),
                right: s,
            });
            assert!(
                l[0].abs() < 0.05 && l[3] > l[0],
                "phase {phase}: starts {} then {}",
                l[0],
                l[3]
            );
        }
    }

    #[test]
    fn left_only_sits_on_the_side_axis() {
        let s = sine(48_000, 440.0, 2048, 0.0);
        let pairs = stereo(&Window {
            rate: 48_000,
            left: s,
            right: vec![0.0; 2048],
        });
        assert_eq!(pairs.len(), STEREO_PAIRS * 2);
        assert!(pairs.chunks(2).all(|p| p[1] == 0.0));
        assert!(pairs.chunks(2).any(|p| p[0].abs() > 0.5));
    }

    #[test]
    fn glow_follows_bass_not_treble() {
        let mut g = Glow::default();
        let bass = g.read(
            &Window {
                rate: 48_000,
                left: sine(48_000, 60.0, 4800, 0.0),
                right: sine(48_000, 60.0, 4800, 0.0),
            },
            4800,
        );
        let mut g = Glow::default();
        let treble = g.read(
            &Window {
                rate: 48_000,
                left: sine(48_000, 5000.0, 4800, 0.0),
                right: sine(48_000, 5000.0, 4800, 0.0),
            },
            4800,
        );
        assert!(
            bass.bass > 0.6 && treble.bass < 0.3,
            "bass {} treble {}",
            bass.bass,
            treble.bass
        );
        assert!(bass.loudness > 0.6 && treble.loudness > 0.6);
    }

    #[test]
    fn silence_has_no_glow() {
        let mut g = Glow::default();
        let r = g.read(
            &Window {
                rate: 48_000,
                left: vec![0.0; 800],
                right: vec![0.0; 800],
            },
            800,
        );
        assert_eq!((r.loudness, r.bass), (0.0, 0.0));
    }
}
