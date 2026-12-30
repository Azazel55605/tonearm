//! Estimated tempo from onset autocorrelation and key from pitch-class
//! profiles. Both can be ambiguous, so permit missing estimates.
use super::{EDGE_MS, Edge, rhythm};
use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex32};
use std::sync::Arc;

const N: usize = 4096;

pub(super) struct Music {
    rate: u32,
    tick: u32,
    energy: f32,
    previous: f32,
    onsets: Vec<f32>,
    levels: Vec<f32>,
    stride: u32,
    sum: f32,
    count: u32,
    input: Vec<f32>,
    window: Vec<f32>,
    fft: Arc<dyn RealToComplex<f32>>,
    output: Vec<Complex32>,
    scratch: Vec<Complex32>,
    pub(super) summary: Option<super::profile::Summary>,
    pub(super) chroma: [f32; 12],
}

impl Music {
    pub(super) fn new(rate: u32) -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(N);
        Self {
            rate,
            tick: 0,
            energy: 0.,
            previous: 0.,
            onsets: vec![],
            levels: vec![],
            stride: (rate / 11_025).max(1),
            sum: 0.,
            count: 0,
            input: Vec::with_capacity(N),
            window: (0..N)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos())
                .collect(),
            output: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            summary: None,
            chroma: [0.; 12],
        }
    }

    pub(super) fn add(&mut self, peak: f32, mono: f32) {
        // Positive changes in 10 ms RMS, independent of the source sample rate.
        self.energy += peak * peak;
        self.tick += 100;
        if self.tick >= self.rate {
            let level = (self.energy * 100. / self.rate as f32).sqrt();
            let onset = (level - self.previous).max(0.);
            if let Some(summary) = &mut self.summary {
                summary.level(level, onset);
            }
            if self.levels.len() < (EDGE_MS / 10) as usize {
                self.onsets.push(onset);
                self.levels.push(level);
            }
            self.previous = level;
            self.energy = 0.;
            self.tick -= self.rate;
        }

        // Low-pass by averaging before decimating for the pitch estimate.
        self.sum += mono;
        self.count += 1;
        if self.count == self.stride {
            self.input
                .push(self.sum / self.stride as f32 * self.window[self.input.len()]);
            self.sum = 0.;
            self.count = 0;
            if self.input.len() == N {
                self.analyse_window();
            }
        }
    }

    fn analyse_window(&mut self) {
        self.fft
            .process_with_scratch(&mut self.input, &mut self.output, &mut self.scratch)
            .expect("fixed real FFT shape");
        self.input.clear();
        let hz = self.rate as f32 / (self.stride as f32 * N as f32);
        for (i, bins) in self.output.windows(3).enumerate() {
            let [l, mid, r] = [bins[0].norm(), bins[1].norm(), bins[2].norm()];
            if let Some(summary) = &mut self.summary {
                summary.bin((i as f32 + 1.) * hz, mid, mid > l && mid > r);
            }
            if mid <= l || mid <= r || mid < 0.01 {
                continue;
            }
            let offset = 0.5 * (l - r) / (l - 2. * mid + r);
            let freq = (i as f32 + 1. + offset) * hz;
            if (55.0..=2500.).contains(&freq) {
                let note = (69. + 12. * (freq / 440.).log2()).round() as usize;
                self.chroma[note % 12] += mid.sqrt();
            }
        }
    }

    pub(super) fn profile(&self) -> Option<super::Profile> {
        self.summary.as_ref()?.finish(key(&self.chroma).0)
    }

    pub(super) fn estimates(&self) -> (Option<u16>, Option<String>) {
        self.profile().map_or_else(
            || (tempo(&self.onsets), key(&self.chroma).0),
            |p| (p.bpm, p.key),
        )
    }

    pub(super) fn edge(&self, start_ms: u64, end_ms: u64, chroma: &[f32; 12], outro: bool) -> Edge {
        let (key, key_confidence) = key(chroma);
        let mut edge = Edge {
            start_ms,
            end_ms,
            key,
            key_confidence,
            ..Edge::default()
        };
        rhythm::measure(
            &mut edge,
            &self.levels,
            &self.onsets[..self.levels.len()],
            outro,
        );
        edge
    }
}

pub(super) fn tempo(onsets: &[f32]) -> Option<u16> {
    if onsets.len() < 500 {
        return None;
    }
    let energy: f32 = onsets.iter().map(|s| s * s).sum();
    let mean: f32 = onsets.iter().sum::<f32>() / onsets.len() as f32;
    if energy < 0.0001 {
        return None;
    }
    let mut best = (0_f32, 0);
    for lag in 30..=100 {
        let score = onsets[lag..]
            .iter()
            .zip(onsets)
            .map(|(a, b)| (a - mean) * (b - mean))
            .sum::<f32>()
            / energy;
        if score > best.0 {
            best = (score, lag);
        }
    }
    (best.0 >= 0.15).then(|| (6000. / best.1 as f32).round() as u16)
}

// Krumhansl-Schmuckler major/minor templates, rotated through all twelve tonics.
pub(super) const NAMES: [&str; 12] = [
    "C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B",
];
fn key(notes: &[f32; 12]) -> (Option<String>, f32) {
    let mut best = (0.45, 0, "");
    let mut second: f32 = 0.;
    let mean = notes.iter().sum::<f32>() / 12.;
    if mean == 0. || notes.iter().filter(|&&n| n > mean).count() < 3 {
        return (None, 0.);
    }
    for (mode, profile) in [
        (
            "major",
            [
                6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
            ],
        ),
        (
            "minor",
            [
                6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
            ],
        ),
    ] {
        let centre = profile.iter().sum::<f32>() / 12.;
        for root in 0..12 {
            let (mut dot, mut a, mut b) = (0., 0., 0.);
            for (i, p) in profile.iter().enumerate() {
                let x = notes[(i + root) % 12] - mean;
                let y = p - centre;
                dot += x * y;
                a += x * x;
                b += y * y;
            }
            let score = dot / (a * b).sqrt();
            if score > best.0 {
                second = best.0;
                best = (score, root, mode);
            } else {
                second = second.max(score);
            }
        }
    }
    if best.2.is_empty() {
        return (None, 0.);
    }
    let confidence = best.0 * ((best.0 - second) * 5.).clamp(0., 1.);
    (Some(format!("{} {}", NAMES[best.1], best.2)), confidence)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pulsed_major_chord_and_silence() {
        let mut music = Music::new(44_100);
        for _ in 0..44_100 * 6 {
            music.add(0., 0.);
        }
        assert_eq!(music.estimates(), (None, None));
        for i in 0..44_100 * 12 {
            let phase = i as f32 * std::f32::consts::TAU / 44_100.;
            let s = ((phase * 261.63).sin() + (phase * 329.63).sin() + (phase * 392.).sin())
                * if i % 22_050 < 3000 { 0.32 } else { 0.08 };
            music.add(s.abs(), s);
        }
        assert_eq!(music.estimates(), (Some(120), Some("C major".into())));
    }
}
