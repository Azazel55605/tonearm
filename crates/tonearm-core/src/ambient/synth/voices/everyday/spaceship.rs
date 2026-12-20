use super::super::{Hit, TAU, Voice, balance, drift, pct, pressure_band, roll, smooth};
use crate::ambient::catalogue::Spaceship;

impl Voice<'_> {
    fn reactor(&mut self, power: f64) {
        if power == 0. {
            return;
        }
        // Two drive units share a low fundamental but beat against each
        // other higher up. Keep audible harmonics on small speakers too.
        let phase = TAU * roll(self.key(1));
        for side in 0..2 {
            let gain = power * if self.ch == side { 1. } else { 0.53 };
            let hz = 49. + side as f64 * 0.21;
            let load = |t: f64| (TAU * (0.32 + power * 0.83) * t + phase).sin();
            let cycle = |t: f64| hz * t + 0.44 * (0.68 * t + phase).sin() + 0.027 * load(t);
            for (multiple, amount) in [
                (1., 0.076),
                (2., 0.049),
                (3., 0.046),
                (5., 0.023),
                (8., 0.013),
            ] {
                self.oscillator(
                    |t| multiple * cycle(t),
                    |t| gain * amount * (0.78 + 0.21 * load(t)),
                );
            }
        }
        self.pressure(self.key(2), 87., |t| {
            0.039 * power * (0.91 + 0.31 * (1.63 * t).cos())
        });
    }

    fn ship_air(&mut self, amount: f64) {
        if amount == 0. {
            return;
        }
        let duct = self.key(3 + self.ch as u64);
        let swell = |t| amount * (0.51 + 0.48 * drift(t, 6.4, duct));
        self.pressure(duct, 217., |t| 0.034 * swell(t));
        self.pressure(duct ^ 1, 567., |t| 0.013 * swell(t));
        // Long, gently drifting air-column resonances. These stand out
        // inside the sleeping pod, away from the drives and instruments.
        for (i, (hz, amp)) in [
            (98., 0.032),
            (146.83, 0.038),
            (220., 0.021),
            (293.66, 0.014),
        ]
        .into_iter()
        .enumerate()
        {
            let key = self.key(10 + i as u64);
            let phase = TAU * roll(key);
            let offset = self.ch as f64 * 0.074 * (i + 1) as f64;
            self.oscillator(
                |t| hz * t + 0.19 * (0.71 * t + phase).sin() + offset,
                |t| amp * swell(t) * (0.49 + 0.75 * drift(t, 3.8, key)),
            );
        }
    }

    fn actuator(&mut self, h: Hit, level: f64) {
        // A latch releases, a servo moves under load and the mechanism
        // seats again. A softer second impact travels through the hull.
        let travel = 0.73 + 1.38 * h.draw(4);
        for (at, gain) in [(h.at, 0.74), (h.at + travel, 1.)] {
            let strike = level * gain * h.gain;
            self.ring(at, 81., 0.14, 0.128 * strike);
            self.ring(at, 271., 0.055, 0.067 * strike);
            self.ring(at + 0.086, 156., 0.18, 0.045 * strike);
            self.ring(at + 0.035, 743., 0.042, 0.032 * strike);
        }
        let hz = 125. + 55. * h.draw(5);
        let mut valve = pressure_band(h.key, 398.);
        self.transient(h.at, travel, h.gain * level, |t| {
            let u = t / travel;
            let motor = smooth(t / 0.25) * smooth((travel - t) / 0.33);
            // Integrate a parabolic speed curve for a continuous glide.
            let phase = TAU * hz * t * (1. + 0.56 * u * (1. - 2. * u / 3.));
            let (s, c) = phase.sin_cos();
            motor * (0.039 * s + 0.049 * s * c + 0.045 * valve(t))
        });
    }

    fn console(&mut self, h: Hit, amount: f64) {
        // A short sequence from a single panel and a diffuse return from
        // the opposite wall. Leave gaps between readouts.
        let tones = [392., 493.88, 587.33, 783.99, 880.];
        let first = (h.draw(3) * 3.) as usize;
        let spacing = 0.128 + 0.17 * h.draw(4);
        for i in 0..(2 + (h.draw(5) * 3.) as usize) {
            let at = h.at + i as f64 * spacing;
            let hz = tones[(first + i) % tones.len()];
            let gain = amount * h.gain * 0.096 / (1. + 0.32 * i as f64);
            self.transient(at, 0.39, gain, |t| {
                let envelope = smooth(t / 0.036) * smooth((0.39 - t) / 0.34);
                let phase = TAU * (hz * t - 0.29 * smooth(t / 0.074));
                let (s, c) = phase.sin_cos();
                envelope * s * (1. + 0.36 * c)
            });
            let echo = balance(self.ch, 0.67 - h.draw(1) * 1.34);
            self.ring(at + 0.184, hz * 1.003, 0.25, 0.29 * gain * echo);
        }
    }

    pub(in super::super) fn spaceship(&mut self, s: Spaceship) {
        self.reactor(pct(s.engine));
        self.ship_air(pct(s.air));
        let machinery = pct(s.machinery);
        if machinery > 0. {
            let phase = TAU * roll(self.key(22));
            let cycle = |t: f64| (TAU * t * (1.5 + 2.2 * machinery) + phase).cos();
            for (hz, gain) in [(73.45, 0.036), (220.38, 0.033), (441.7, 0.018)] {
                self.oscillator(
                    |t| t * hz + 0.051 * cycle(t),
                    |t| machinery * gain * (0.74 + 0.26 * cycle(t)),
                );
            }
            self.events(20, 7.8 - 4.1 * machinery, 3.3, 0.66, |v, h| {
                v.actuator(h, machinery);
            });
        }
        let pulses = pct(s.pulses);
        if pulses > 0. {
            self.events(21, 6.6 - 3.9 * pulses, 2.6, 0.73, |v, h| {
                v.console(h, pulses);
            });
        }
    }
}
