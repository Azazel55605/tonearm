use super::{TAU, Voice, band, drift, pct, roll};
use crate::ambient::catalogue::{Binaural, Bowls, Chimes, Chord, Drone, Green, Material, Space};

impl Voice<'_> {
    /// A shared mid and opposite side keep perceived level stable with width.
    fn spectrum(&mut self, width: u8, movement: f64, weight: impl Fn(f64) -> f64) {
        let side = pct(width);
        let gain = 0.21 * self.level / (1. + side * side).sqrt();
        let seed = self.key(3);
        let envelope = |t| 1. - movement * drift(t, 3.8, seed) * 0.78;
        let mut shaped = [0.; super::BLOCK];
        let mut power = 0.;
        for octave in 0..=self.scene.octaves {
            let period = 1 << octave;
            let coefficient = weight(period as f64);
            if coefficient < 1e-6 {
                continue;
            }
            power += coefficient * coefficient;
            let key = self.key(10 + u64::from(octave));
            band(
                &mut shaped,
                self.scene.frame,
                period,
                key,
                coefficient,
                true,
            );
            band(
                &mut shaped,
                self.scene.frame,
                period,
                key ^ 0x285e_c163,
                coefficient * if self.ch == 0 { side } else { -side },
                true,
            );
        }
        let norm = gain / power.sqrt().max(0.01);
        let a = envelope(self.scene.start) * norm;
        let step = (envelope(self.scene.end) * norm - a) / super::BLOCK as f64;
        for (i, (dst, sample)) in self.out.iter_mut().zip(shaped).enumerate() {
            *dst += sample * (a + step * i as f64);
        }
    }

    pub(super) fn green(&mut self, s: Green) {
        let target = self.scene.rate / (4. * f64::from(s.centre));
        let spread = 0.46 + pct(s.spread) * 1.69;
        self.spectrum(s.width, 0., |period| {
            let distance = (period / target).log2() / spread;
            (-distance * distance).exp()
        });
    }

    pub(super) fn bright_noise(&mut self, width: u8, movement: u8, violet: bool) {
        // Violet is the first difference of white. Blue combines independent
        // differenced octaves, rolling the amplitude off by 6 dB per octave.
        // Keep the main octave in the audible range at high sample rates.
        let reference = (self.scene.rate / 48_000.).log2().round().exp2();
        self.spectrum(width, pct(movement), |period| {
            if period < reference {
                (period / reference).powi(3)
            } else if violet && period > reference {
                0.
            } else {
                reference / period
            }
        });
    }

    pub(super) fn binaural(&mut self, s: Binaural) {
        // No panning or bleed between the two ear signals.
        self.tone(
            f64::from(s.carrier) + self.ch as f64 * f64::from(s.beat),
            0.18,
        );
    }

    pub(super) fn drone(&mut self, s: Drone) {
        let interval = match s.chord {
            Chord::Fifth => 2.,
            Chord::Minor => 1.189_207,
            Chord::Major => 1.259_921,
        };
        let root = f64::from(s.root);
        let motion = pct(s.movement);
        let warmth = pct(s.warmth);
        let detune = if self.ch == 0 { -0.063 } else { 0.063 };
        for (i, (multiple, gain)) in [
            (1., 0.103),
            (1.5, 0.058),
            (interval, 0.058),
            (0.5, 0.09 * warmth),
            (3., 0.043 * (1. - warmth)),
            (4., 0.028 * (1. - warmth)),
        ]
        .into_iter()
        .enumerate()
        {
            let key = self.key(i as u64);
            let phase = roll(key) * TAU;
            let hz = multiple * root + detune;
            self.oscillator(
                |t| hz * t + motion * 0.56 * (t * 0.53 + phase).sin(),
                |t| gain * (1. - motion * 0.68 * drift(t, 3.5, key)),
            );
        }
    }

    pub(super) fn bowls(&mut self, s: Bowls) {
        let sustain = 0.49 + 2.35 * pct(s.sustain);
        let bright = pct(s.brightness);
        self.events(1, f64::from(s.interval), 6. * sustain, 0.21, |v, h| {
            let hz = f64::from(s.pitch) * (0.997 + 0.006 * h.draw(3));
            let gain = h.gain * (f64::from(s.interval) / (2. * sustain)).min(1.).sqrt();
            for (multiple, amp, decay) in [
                (1., 0.137, 1.),
                (1.004, 0.061, 0.97),
                (2.71, 0.087 * bright, 0.54),
                (5.16, 0.048 * bright, 0.34),
                (8.27, 0.032 * bright, 0.13),
            ] {
                v.ring(h.at, hz * multiple, sustain * decay, amp * gain);
            }
        });
    }

    pub(super) fn chimes(&mut self, s: Chimes) {
        let activity = pct(s.activity);
        let (decay, partial, brightness) = match s.material {
            Material::Bamboo => (0.11, 2.24, 0.16),
            Material::Glass => (0.43, 3.31, 0.52),
            Material::Metal => (0.87, 2.76, 0.31),
        };
        let tau = decay * (0.39 + 1.24 * pct(s.sustain));
        let pitches = [1., 1.125, 1.25, 1.5, 1.667, 2.];
        self.events(
            1,
            1. / (0.135 + activity * 0.89),
            1. + tau * 6.,
            0.89,
            |v, h| {
                for i in 0..=(h.draw(3) * activity * 4.) as u64 {
                    let at = h.at + i as f64 * (0.071 + h.draw(6) * 0.14);
                    let hz = f64::from(s.pitch) * pitches[(6. * h.draw(8 + i)) as usize];
                    let amp = h.gain * (0.056 + 0.056 * h.draw(17 + i));
                    v.ring(at, hz, tau, amp);
                    v.ring(at, hz * partial, tau * 0.43, amp * brightness);
                    v.ring(at, hz * 0.5, 0.031, amp * 0.39);
                }
            },
        );
    }

    pub(super) fn space(&mut self, s: Space) {
        let depth = pct(s.depth);
        let velocity = 0.049 + 0.28 * pct(s.drift);
        let shimmer = pct(s.shimmer);
        for (i, hz) in [36., 54., 108., 216., 323.6, 432., 648.3]
            .into_iter()
            .enumerate()
        {
            let key = self.key(3 + i as u64);
            let phase = TAU * roll(key) + self.ch as f64 * 0.17;
            let gain = if i < 3 {
                0.085 * depth
            } else {
                0.037 * shimmer
            };
            self.oscillator(
                |t| hz * t + 5.4 * (t * velocity + phase).sin(),
                |t| gain * (0.58 + 0.42 * (t * velocity * 0.73 + phase).sin()),
            );
        }
        self.events(11, 7., 5.2, 0.93, |v, h| {
            let hz = 550. + 720. * h.draw(5);
            v.sweep(h.at, 5.2, hz, hz * 0.48, h.gain * shimmer * 0.023);
        });
    }
}
