use super::{TAU, Voice, band, drift, pct, roll, upsample};
use crate::ambient::catalogue::{Binaural, Bowls, Chimes, Chord, Drone, Green, Material};

mod space;

impl Voice<'_> {
    /// A shared mid and opposite side keep perceived level stable with width.
    fn spectrum(&mut self, width: u8, movement: f64, weight: impl Fn(f64) -> f64) {
        let side = pct(width);
        let gain = 0.21 * self.level / (1. + side * side).sqrt();
        let seed = self.key(3);
        let envelope = |t| 1. - movement * drift(t, 3.8, seed) * 0.78;
        let octaves = 0..=self.scene.octaves;
        let weights = octaves.map(|i| (i, weight(f64::from(1u32 << i))));
        let weights: Vec<_> = weights.filter(|(_, w)| *w >= 1e-6).collect();
        let power: f64 = weights.iter().map(|(_, w)| w * w).sum();
        let norm = gain / power.sqrt().max(0.01);
        let scene = self.scene;
        let [early, late] = [scene.start, scene.end].map(|t| envelope(t) * norm);
        let side = if self.ch == 0 { side } else { -side };
        let keys = self.key(10);
        upsample::add(
            self.out,
            scene.frame,
            scene.ratio,
            early,
            late,
            |bed, at| {
                for (octave, w) in weights {
                    let key = keys ^ u64::from(octave).wrapping_mul(0x632b_e59b_d9b4_e019);
                    band(bed, at, 1 << octave, key, w, true);
                    band(bed, at, 1 << octave, key ^ 0x285e_c163, w * side, true);
                }
            },
        );
    }

    pub(super) fn green(&mut self, s: Green) {
        let target = self.scene.base / (4. * f64::from(s.centre));
        let spread = 0.46 + pct(s.spread) * 1.69;
        self.spectrum(s.width, 0., |period| {
            let distance = (period / target).log2() / spread;
            (-distance * distance).exp()
        });
    }

    pub(super) fn bright_noise(&mut self, width: u8, movement: u8, violet: bool) {
        // Violet is the first difference of white. Blue combines independent
        // differenced octaves, rolling the amplitude off by 6 dB per octave.
        self.spectrum(width, pct(movement), |period| {
            if violet && period > 1. {
                0.
            } else {
                1. / period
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
            // A thin halo, so the chord survives on a phone's speaker.
            (6., 0.011 * (1.3 - warmth)),
            (8., 0.008 * (1.3 - warmth)),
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
                (2.71, 0.014 + 0.08 * bright, 0.54),
                (5.16, 0.008 + 0.045 * bright, 0.34),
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
}
