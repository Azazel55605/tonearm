//! Level meters: RMS, sample peak, peak hold, true peak, VU and clips.

use super::Window;
use tonearm_core::signal_path::{AudioFormat, SampleEncoding};

pub const METER_FLOOR_DB: f32 = -120.0;
/// Peak hold stays this long, then falls.
const HOLD_SECS: f32 = 1.5;
const HOLD_FALL_DB_PER_SEC: f32 = 20.0;
/// VU meters reach 99% of a step in 300 ms: a one-pole with τ = 300 ms / ln 100.
const VU_TAU: f32 = 0.300 / 4.605;
/// The original sample and three fractional phases of a windowed-sinc interpolator.
const OVERSAMPLE: usize = 4;
const TAPS: usize = 12;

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
    phases: [[f32; TAPS]; OVERSAMPLE - 1],
}

pub(super) fn db(linear: f32) -> f32 {
    if linear <= 0.0 {
        METER_FLOOR_DB
    } else {
        (20.0 * linear.log10()).max(METER_FLOOR_DB)
    }
}

impl Default for Meters {
    fn default() -> Self {
        let phases = std::array::from_fn(|p| {
            let mut taps: [f32; TAPS] = std::array::from_fn(|t| {
                let x = t as f32 - (TAPS / 2 - 1) as f32 - (p + 1) as f32 / OVERSAMPLE as f32;
                let angle = std::f32::consts::PI * x;
                let window = 0.5 + 0.5 * (angle / (TAPS / 2) as f32).cos();
                angle.sin() / angle * window
            });
            // Every phase has unity DC gain.
            let gain: f32 = taps.iter().sum();
            for k in &mut taps {
                *k /= gain;
            }
            taps
        });
        Self {
            hold: [METER_FLOOR_DB; 2],
            held_for: [0.0; 2],
            vu: [0.0; 2],
            phases,
        }
    }
}

impl Meters {
    /// Reads the last `frame_frames` frames of `w`. `dt` is the time since the last read.
    pub fn read(
        &mut self,
        w: &Window,
        frame_frames: usize,
        dt: f32,
        format: Option<AudioFormat>,
    ) -> MeterReading {
        let positive_full_scale = format
            .filter(|f| f.encoding == SampleEncoding::PcmInt)
            .map_or(1.0, |f| {
                1.0 - 1.0 / (1_u32 << (f.bit_depth.clamp(1, 32) - 1)) as f32
            });
        let channels = format.map_or(2, |f| usize::from(f.channels));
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
                if c < channels && (*x <= -1.0 || *x >= positive_full_scale) {
                    out.clips += 1;
                }
            }
            let rms = if n == 0 { 0.0 } else { (sum / n as f32).sqrt() };
            out.rms[c] = db(rms);
            out.peak[c] = db(peak);
            // Oversample for the true peak, using the taps before the frame as history.
            for history in ch[start.saturating_sub(TAPS - 1)..].windows(TAPS) {
                for phase in &self.phases {
                    let interpolated: f32 = history.iter().zip(phase).map(|(x, k)| x * k).sum();
                    true_peak = true_peak.max(interpolated.abs());
                }
            }
            true_peak = true_peak.max(peak);
            // Peak hold.
            if out.peak[c] >= self.hold[c] {
                self.hold[c] = out.peak[c];
                self.held_for[c] = 0.0;
            } else {
                let decay = (self.held_for[c] + dt - HOLD_SECS).clamp(0.0, dt);
                self.held_for[c] = (self.held_for[c] + dt).min(HOLD_SECS);
                self.hold[c] = (self.hold[c] - HOLD_FALL_DB_PER_SEC * decay).max(out.peak[c]);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn w(left: Vec<f32>, right: Vec<f32>) -> Window {
        Window {
            rate: 48_000,
            left,
            right,
        }
    }

    #[test]
    fn silence_reads_the_floor() {
        let mut m = Meters::default();
        let r = m.read(&w(vec![0.0; 800], vec![0.0; 800]), 800, 1.0 / 60.0, None);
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
        let r = m.read(&w(l, vec![0.0; 800]), 800, 1.0 / 60.0, None);
        assert_eq!(r.clips, 2);
        assert!(r.peak[0].abs() < 1e-4);
    }

    #[test]
    fn a_sine_reads_minus_three_db_rms() {
        let s: Vec<f32> = (0..4800)
            .map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut m = Meters::default();
        let r = m.read(&w(s.clone(), s), 4800, 0.1, None);
        assert!((r.rms[0] + 3.01).abs() < 0.05, "{}", r.rms[0]);
    }

    #[test]
    fn true_peak_finds_peaks_between_samples() {
        // fs/4 at 45°: every sample is ±0.707, the wave itself reaches 1.0.
        let s: Vec<f32> = (0..800)
            .map(|i| (std::f32::consts::FRAC_PI_2 * i as f32 + std::f32::consts::FRAC_PI_4).sin())
            .collect();
        let mut m = Meters::default();
        let r = m.read(&w(s.clone(), s), 800, 1.0 / 60.0, None);
        assert!((r.peak[0] + 3.01).abs() < 0.05);
        assert!(r.true_peak > -0.5, "true peak {}", r.true_peak);
    }

    #[test]
    fn peak_hold_stays_then_falls() {
        let mut m = Meters::default();
        m.read(&w(vec![1.0; 800], vec![1.0; 800]), 800, 0.1, None);
        let held = m.read(&w(vec![0.0; 800], vec![0.0; 800]), 800, 1.0, None);
        assert!(held.peak_hold[0] > -0.01);
        let fallen = m.read(&w(vec![0.0; 800], vec![0.0; 800]), 800, 1.0, None);
        assert!((fallen.peak_hold[0] + 10.0).abs() < 0.01);
    }
}
