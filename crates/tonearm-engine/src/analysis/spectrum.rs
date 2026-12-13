//! 64 log-spaced bands from 20 Hz to 20 kHz.

use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex32};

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

struct Transform {
    rate: u32,
    fft: Arc<dyn RealToComplex<f32>>,
    hann: Vec<f32>,
    input: Vec<f32>,
    output: Vec<Complex32>,
    scratch: Vec<Complex32>,
    bins: [(usize, usize); BANDS],
}

impl Transform {
    fn new(rate: u32) -> Self {
        let n = Spectrum::frames_needed(rate);
        let fft = RealFftPlanner::new().plan_fft_forward(n);
        let edges = band_edges();
        let hz_per_bin = rate as f32 / n as f32;
        let bins = std::array::from_fn(|i| {
            if edges[i] >= rate as f32 / 2.0 {
                return (0, 0);
            }
            let first = ((edges[i] / hz_per_bin).round() as usize).clamp(1, n / 2);
            let end = ((edges[i + 1] / hz_per_bin).round() as usize).clamp(first + 1, n / 2 + 1);
            (first, end)
        });
        Self {
            rate,
            hann: (0..n)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
                .collect(),
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            bins,
        }
    }

    fn channel(&mut self, pcm: &[f32], bands: &mut [f32; BANDS]) {
        let n = self.input.len();
        let count = pcm.len().min(n);
        self.input[..n - count].fill(0.0);
        for ((out, window), sample) in self.input[n - count..]
            .iter_mut()
            .zip(&self.hann[n - count..])
            .zip(&pcm[pcm.len() - count..])
        {
            *out = sample * window;
        }
        self.fft
            .process_with_scratch(&mut self.input, &mut self.output, &mut self.scratch)
            .expect("buffers match FFT plan");
        for (band, &(first, end)) in bands.iter_mut().zip(&self.bins) {
            for bin in &self.output[first..end] {
                *band = band.max(bin.norm_sqr());
            }
        }
    }
}

pub(super) struct Spectrum {
    transform: Option<Transform>,
    smoothed: [f32; BANDS],
    /// A spectrogram needs the actual level in each time slice, before bar decay.
    pub(super) instant: [f32; BANDS],
}

impl Default for Spectrum {
    fn default() -> Self {
        Self {
            transform: None,
            smoothed: [SPECTRUM_FLOOR_DB; BANDS],
            instant: [SPECTRUM_FLOOR_DB; BANDS],
        }
    }
}

impl std::fmt::Debug for Spectrum {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spectrum")
            .field("smoothed", &self.smoothed)
            .finish_non_exhaustive()
    }
}

impl Spectrum {
    pub fn frames_needed(rate: u32) -> usize {
        ((rate / 12) as usize)
            .next_power_of_two()
            .clamp(2048, 32_768)
    }

    pub fn bands(&mut self, w: &Window, dt: f32) -> [f32; BANDS] {
        if self.transform.as_ref().is_none_or(|t| t.rate != w.rate) {
            self.transform = Some(Transform::new(w.rate));
            self.smoothed.fill(SPECTRUM_FLOOR_DB);
        }
        let t = self.transform.as_mut().expect("created above");
        let mut powers = [0.0; BANDS];
        // Independent channel peaks keep opposite-polarity stereo audible in the spectrum.
        t.channel(&w.left, &mut powers);
        t.channel(&w.right, &mut powers);
        let scale = (4.0 / t.input.len() as f32).powi(2);
        for ((value, instant), power) in self.smoothed.iter_mut().zip(&mut self.instant).zip(powers)
        {
            let db = (10.0 * (power * scale).max(1e-9).log10()).clamp(SPECTRUM_FLOOR_DB, 0.0);
            *instant = db;
            *value = db.max(*value - FALL_DB_PER_SEC * dt);
        }
        self.smoothed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, rate: u32, frames: usize, amp: f32) -> Window {
        let s: Vec<f32> = (0..frames)
            .map(|i| amp * (std::f32::consts::TAU * freq * i as f32 / rate as f32).sin())
            .collect();
        Window {
            rate,
            left: s.clone(),
            right: s,
        }
    }

    fn band_of(freq: f32) -> usize {
        band_edges()
            .windows(2)
            .position(|e| freq >= e[0] && freq < e[1])
            .unwrap()
    }

    #[test]
    fn a_sine_peaks_in_its_own_band() {
        for rate in [44_100, 96_000, 384_000] {
            let mut s = Spectrum::default();
            let w = sine(1000.0, rate, Spectrum::frames_needed(rate), 1.0);
            let b = s.bands(&w, 1.0);
            let peak = (0..BANDS).max_by(|a, c| b[*a].total_cmp(&b[*c])).unwrap();
            assert_eq!(peak, band_of(1000.0), "rate {rate}");
            assert!(
                b[peak] > -3.0,
                "a full-scale sine reads near 0 dB, got {}",
                b[peak]
            );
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
        let b = s.bands(
            &sine(5000.0, 22_050, Spectrum::frames_needed(22_050), 1.0),
            1.0,
        );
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
        assert!(
            next < loud && next > loud - 2.0,
            "falls about 1 dB per frame at 60 fps"
        );
    }
}
