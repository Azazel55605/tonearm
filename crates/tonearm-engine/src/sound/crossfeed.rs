//! Bauer stereophonic-to-binaural crossfeed (after libbs2b by Boris Mikhaylov): each channel
//! gets a low-passed copy of the other, and a matching high boost keeps the overall tone, so
//! mono stays at unity.

use std::f64::consts::PI;

#[derive(Debug, Clone, Default)]
pub struct Bs2b {
    a0_lo: f64,
    b1_lo: f64,
    a0_hi: f64,
    a1_hi: f64,
    b1_hi: f64,
    gain: f64,
    lo: [f64; 2],
    hi: [f64; 2],
    asis: [f64; 2],
}

impl Bs2b {
    #[must_use]
    pub fn new(fcut: f64, feed_db: f64, rate: u32) -> Self {
        let mut x = Self::default();
        x.set(fcut, feed_db, rate);
        x
    }

    /// New settings; the filter memory is kept.
    pub fn set(&mut self, fcut: f64, feed_db: f64, rate: u32) {
        let fs = f64::from(rate.max(1));
        let low_db = feed_db * -5.0 / 6.0 - 3.0;
        let high_db = feed_db / 6.0 - 3.0;
        let low_gain = 10f64.powf(low_db / 20.0);
        let high_loss = 1.0 - 10f64.powf(high_db / 20.0);
        let high_cutoff = fcut * 2f64.powf((low_db - 20.0 * high_loss.log10()) / 12.0);
        let x = (-2.0 * PI * fcut / fs).exp();
        self.b1_lo = x;
        self.a0_lo = low_gain * (1.0 - x);
        let x = (-2.0 * PI * high_cutoff / fs).exp();
        self.b1_hi = x;
        self.a0_hi = 1.0 - high_loss * (1.0 - x);
        self.a1_hi = -x;
        self.gain = 1.0 / (1.0 - high_loss + low_gain);
    }

    pub fn reset(&mut self) {
        self.lo = [0.0; 2];
        self.hi = [0.0; 2];
        self.asis = [0.0; 2];
    }

    /// Processes interleaved stereo in place.
    pub fn process(&mut self, buf: &mut [f64]) {
        for f in buf.as_chunks_mut::<2>().0 {
            let (l, r) = (f[0], f[1]);
            self.lo[0] = self.a0_lo * l + self.b1_lo * self.lo[0];
            self.lo[1] = self.a0_lo * r + self.b1_lo * self.lo[1];
            self.hi[0] = self.a0_hi * l + self.a1_hi * self.asis[0] + self.b1_hi * self.hi[0];
            self.hi[1] = self.a0_hi * r + self.a1_hi * self.asis[1] + self.b1_hi * self.hi[1];
            self.asis = [l, r];
            f[0] = (self.hi[0] + self.lo[1]) * self.gain;
            f[1] = (self.hi[1] + self.lo[0]) * self.gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_core::sound::Crossfeed;

    fn settle(x: &mut Bs2b, l: f64, r: f64) -> (f64, f64) {
        let mut buf = vec![0.0; 96_000 * 2];
        for f in buf.as_chunks_mut::<2>().0 {
            f[0] = l;
            f[1] = r;
        }
        x.process(&mut buf);
        (buf[buf.len() - 2], buf[buf.len() - 1])
    }

    #[test]
    fn low_frequencies_feed_across_at_the_preset_level() {
        for level in [Crossfeed::Light, Crossfeed::Medium, Crossfeed::Strong] {
            let (fc, feed) = level.bs2b().unwrap();
            let mut x = Bs2b::new(fc, feed, 48_000);
            let (l, r) = settle(&mut x, 0.5, 0.0);
            assert!((20.0 * (r / l).log10() + feed).abs() < 0.05, "{level:?}");
        }
    }

    #[test]
    fn stereo_impulses_match_libbs2b_and_increase_with_strength() {
        // First two stereo frames from libbs2b 3.1.0, double precision, 48 kHz, left impulse 0.5.
        let mut previous_feed = 0.0;
        for (level, expected) in [
            (
                Crossfeed::Light,
                [
                    0.433_559_512_298,
                    0.010_233_095_651,
                    -0.006_523_044_536,
                    0.009_398_427_033,
                ],
            ),
            (
                Crossfeed::Medium,
                [
                    0.408_976_781_527,
                    0.014_615_934_164,
                    -0.009_095_045_021,
                    0.013_336_205_156,
                ],
            ),
            (
                Crossfeed::Strong,
                [
                    0.394_690_923_092,
                    0.016_342_575_457,
                    -0.009_930_853_786,
                    0.014_911_666_721,
                ],
            ),
        ] {
            let (fc, feed) = level.bs2b().unwrap();
            let mut processor = Bs2b::new(fc, feed, 48_000);
            let mut impulse = [0.5, 0.0, 0.0, 0.0];
            processor.process(&mut impulse);
            for (actual, reference) in impulse.into_iter().zip(expected) {
                assert!(
                    (actual - reference).abs() < 1e-10,
                    "{level:?}: {actual} vs {reference}"
                );
            }
            let (_, opposite) = settle(&mut processor, 0.5, 0.0);
            assert!(opposite > previous_feed);
            previous_feed = opposite;
        }
    }

    #[test]
    fn mono_passes_at_unity() {
        let (fc, feed) = Crossfeed::Medium.bs2b().unwrap();
        let mut x = Bs2b::new(fc, feed, 44_100);
        let (l, r) = settle(&mut x, 0.5, 0.5);
        assert!((l - 0.5).abs() < 1e-6 && (r - 0.5).abs() < 1e-6);
    }

    #[test]
    fn high_frequencies_stay_mostly_on_their_side() {
        let (fc, feed) = Crossfeed::Strong.bs2b().unwrap();
        let mut x = Bs2b::new(fc, feed, 48_000);
        let mut buf: Vec<f64> = (0..48_000)
            .flat_map(|i| {
                let v =
                    0.5 * (2.0 * std::f64::consts::PI * 10_000.0 * f64::from(i) / 48_000.0).sin();
                [v, 0.0]
            })
            .collect();
        x.process(&mut buf);
        let power = |c: usize| {
            buf[48_000..]
                .iter()
                .skip(c)
                .step_by(2)
                .map(|v| v * v)
                .sum::<f64>()
        };
        let ratio_db = 10.0 * (power(1) / power(0)).log10();
        assert!(ratio_db < -(feed + 15.0), "{ratio_db}");
    }
}
