//! The EQ: a preamp and a cascade of biquads per channel, in 64-bit float (transposed direct
//! form II).

use tonearm_core::sound::{Coefficients, EqPreset};

#[derive(Debug, Clone)]
pub struct Eq {
    channels: usize,
    preamp_db: f64,
    gain: f64,
    coeffs: Vec<Coefficients>,
    /// `[z1, z2]` per band and channel, band-major.
    state: Vec<[f64; 2]>,
}

impl Eq {
    #[must_use]
    pub fn new(preset: &EqPreset, rate: u32, channels: usize) -> Self {
        let mut eq = Self {
            channels: channels.max(1),
            preamp_db: 0.0,
            gain: 1.0,
            coeffs: Vec::new(),
            state: Vec::new(),
        };
        eq.update(preset, rate);
        eq
    }

    /// New settings. The filter memory is kept while the band count stays the same, so moving
    /// a slider doesn't click.
    pub fn update(&mut self, preset: &EqPreset, rate: u32) {
        self.preamp_db = preset.effective_preamp_db(rate);
        self.gain = 10f64.powf(self.preamp_db / 20.0);
        let coeffs: Vec<_> = preset.bands.iter().map(|b| b.coefficients(rate)).collect();
        if coeffs.len() != self.coeffs.len() {
            self.state = vec![[0.0; 2]; coeffs.len() * self.channels];
        }
        self.coeffs = coeffs;
    }

    /// The preamp applied, after auto headroom.
    #[must_use]
    pub fn preamp_db(&self) -> f64 {
        self.preamp_db
    }

    pub fn reset(&mut self) {
        self.state.fill([0.0; 2]);
    }

    /// Filters interleaved samples in place.
    pub fn process(&mut self, buf: &mut [f64]) {
        let ch = self.channels;
        for (i, x) in buf.iter_mut().enumerate() {
            let c = i % ch;
            let mut v = *x * self.gain;
            for (b, k) in self.coeffs.iter().enumerate() {
                let z = &mut self.state[b * ch + c];
                let y = k.b0 * v + z[0];
                z[0] = k.b1 * v - k.a1 * y + z[1];
                z[1] = k.b2 * v - k.a2 * y;
                v = y;
            }
            *x = v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_core::sound::{Band, BandKind};

    fn sine(freq: f64, rate: u32, frames: u32) -> Vec<f64> {
        (0..frames)
            .map(|i| {
                0.25 * (2.0 * std::f64::consts::PI * freq * f64::from(i) / f64::from(rate)).sin()
            })
            .collect()
    }

    fn rms(s: &[f64]) -> f64 {
        (s.iter().map(|v| v * v).sum::<f64>() / f64::from(u32::try_from(s.len()).unwrap())).sqrt()
    }

    fn preset(kind: BandKind, freq_hz: f64, gain_db: f64, q: f64) -> EqPreset {
        EqPreset {
            id: "t".into(),
            name: "T".into(),
            preamp_db: 0.0,
            auto_headroom: false,
            graphic: false,
            bands: vec![Band {
                kind,
                freq_hz,
                gain_db,
                q,
            }],
        }
    }

    #[test]
    fn measured_gain_matches_the_analytic_response() {
        let rate = 48_000;
        for (kind, f0, gain, q) in [
            (BandKind::Peak, 1000.0, 6.0, 1.0),
            (BandKind::LowShelf, 150.0, -5.0, 0.707),
            (BandKind::HighShelf, 6000.0, 4.0, 0.707),
        ] {
            let p = preset(kind, f0, gain, q);
            for test_freq in [60.0, 150.0, 1000.0, 6000.0, 15_000.0] {
                let input = sine(test_freq, rate, 48_000);
                let mut out = input.clone();
                Eq::new(&p, rate, 1).process(&mut out);
                // Skip the first half: the filter's start-up transient.
                let measured = 20.0 * (rms(&out[24_000..]) / rms(&input[24_000..])).log10();
                let expected = p.response_db(test_freq, rate);
                assert!(
                    (measured - expected).abs() < 0.1,
                    "{kind:?} at {test_freq} Hz"
                );
            }
        }
    }

    #[test]
    fn preamp_scales_and_channels_are_independent() {
        let mut p = preset(BandKind::Peak, 1000.0, 0.0, 1.0);
        p.preamp_db = -6.0;
        let mut eq = Eq::new(&p, 48_000, 2);
        let mut buf = vec![0.5, -0.25, 0.5, -0.25];
        eq.process(&mut buf);
        let g = 10f64.powf(-6.0 / 20.0);
        for (out, input) in buf.iter().zip([0.5, -0.25, 0.5, -0.25]) {
            assert!((out - input * g).abs() < 1e-12);
        }
    }

    #[test]
    fn updating_keeps_the_filter_memory() {
        let p = preset(BandKind::Peak, 500.0, 6.0, 1.0);
        let input = sine(440.0, 48_000, 4800);
        let mut whole = input.clone();
        Eq::new(&p, 48_000, 1).process(&mut whole);
        let mut split = input;
        let mut eq = Eq::new(&p, 48_000, 1);
        eq.process(&mut split[..2400]);
        eq.update(&p, 48_000);
        eq.process(&mut split[2400..]);
        assert_eq!(whole, split);
    }
}
