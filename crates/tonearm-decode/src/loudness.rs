//! Integrated programme loudness, with reusable gated blocks for album analysis.
//! A histogram lets the album apply a single relative gate across all its tracks,
//! even if they were measured on different days or at different sample rates.
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
use ebur128::{Channel, EbuR128, Mode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tonearm_core::signal_path::{AudioFormat, SampleEncoding};

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Blocks {
    // Tenths of a LU, after the absolute gate. Bounded even for long recordings.
    bins: BTreeMap<i16, u64>,
    pub peak_db: Option<f64>,
}

impl Blocks {
    pub fn merge(&mut self, other: Self) {
        for (bin, n) in other.bins {
            *self.bins.entry(bin).or_default() += n;
        }
        self.peak_db = self
            .peak_db
            .into_iter()
            .chain(other.peak_db)
            .reduce(f64::max);
    }

    #[must_use]
    pub fn integrated(&self) -> Option<f64> {
        let mean = |threshold: f64| {
            let mut energy = 0.0;
            let mut count = 0;
            for (&bin, &n) in &self.bins {
                let level = f64::from(bin) / 10.0;
                if level >= threshold {
                    energy += n as f64 * 10_f64.powf(level / 10.0);
                    count += n;
                }
            }
            (count > 0).then(|| 10.0 * (energy / count as f64).log10())
        };
        mean(mean(-70.0)? - 10.0)
    }
}

#[derive(Debug)]
pub struct Meter {
    inner: EbuR128,
    blocks: Blocks,
    step: usize,
    samples: usize,
}

impl Meter {
    #[must_use]
    pub fn new(format: AudioFormat) -> Option<Self> {
        if !matches!(
            format.encoding,
            SampleEncoding::PcmInt | SampleEncoding::PcmFloat
        ) || !(1..=32).contains(&format.channels)
            || !(8000..=768_000).contains(&format.sample_rate)
        {
            return None;
        }
        let mut inner = EbuR128::new(
            u32::from(format.channels),
            format.sample_rate,
            Mode::I | Mode::LRA | Mode::TRUE_PEAK | Mode::HISTOGRAM,
        )
        .ok()?;
        // WAVE order FL FR FC LFE BL BR SL SR. The meter defaults to six speakers.
        if format.channels == 8 {
            inner.set_channel(6, Channel::LeftSurround).ok()?;
            inner.set_channel(7, Channel::RightSurround).ok()?;
        }
        let step = ((format.sample_rate as usize + 5) / 10) * usize::from(format.channels);
        Some(Self {
            inner,
            blocks: Blocks::default(),
            step,
            samples: 0,
        })
    }

    /// Interleaved float PCM. Split at exact 100 ms hops, independent of packet sizes.
    pub fn push(&mut self, mut pcm: &[f32]) -> Option<()> {
        if pcm.iter().any(|v| !v.is_finite()) {
            return None;
        }
        while !pcm.is_empty() {
            let n = pcm.len().min(self.step - self.samples % self.step);
            self.inner.add_frames_f32(&pcm[..n]).ok()?;
            self.samples += n;
            pcm = &pcm[n..];
            if self.samples >= self.step * 4 && self.samples.is_multiple_of(self.step) {
                // Keep the 100 ms phase and the 3 s range threshold even on
                // 32-bit devices playing long, high-rate multichannel files.
                self.samples = self.samples.min(self.step * 30);
                let level = self.inner.loudness_momentary().ok()?;
                if level.is_finite() && level >= -70.0 {
                    *self
                        .blocks
                        .bins
                        .entry((level * 10.0).round() as i16)
                        .or_default() += 1;
                }
            }
        }
        Some(())
    }

    #[must_use]
    pub fn finish(mut self) -> (Blocks, Option<f64>, Option<f64>) {
        let peak = (0..self.inner.channels())
            .filter_map(|ch| self.inner.true_peak(ch).ok())
            .fold(0., f64::max);
        self.blocks.peak_db = (peak > 0.0).then(|| 20.0 * peak.log10());
        let integrated = self.inner.loudness_global().ok().filter(|v| v.is_finite());
        let range =
            self.inner.loudness_range().ok().filter(|v| {
                v.is_finite() && integrated.is_some() && self.samples >= 30 * self.step
            });
        (self.blocks, integrated, range)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn album_gate_matches_combined_ebu_meter_at_mixed_rates() {
        let mut album = Blocks::default();
        let mut expected = Vec::new();
        for (rate, amp, seconds) in [(44100, 0.3, 1), (48000, 0.2, 3), (96000, 0.001, 4)] {
            let mut meter = Meter::new(AudioFormat {
                sample_rate: rate,
                channels: 1,
                encoding: SampleEncoding::PcmFloat,
                bit_depth: 32,
            })
            .unwrap();
            let samples: Vec<_> = (0..rate * seconds)
                .map(|i| amp * (std::f32::consts::TAU * 440. * i as f32 / rate as f32).sin())
                .collect();
            for chunk in samples.chunks(873) {
                meter.push(chunk).unwrap();
            }
            let mut reference = EbuR128::new(1, rate, Mode::I).unwrap();
            reference.add_frames_f32(&samples).unwrap();
            expected.push(reference);
            album.merge(meter.finish().0);
        }
        let integrated = EbuR128::loudness_global_multiple(expected.iter()).unwrap();
        assert!((album.integrated().unwrap() - integrated).abs() < 0.1);
        assert!(album.peak_db.unwrap() > -11.0);
        assert_eq!(Blocks::default().integrated(), None);
    }
}
