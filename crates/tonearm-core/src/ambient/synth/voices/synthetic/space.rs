//! A sustained chord and a more distant, unpitched rumble. Both use the
//! absolute clock, so even a long swell can be joined halfway through.
use super::super::{TAU, Voice, balance, drift, pct, roll, smooth};
use crate::ambient::catalogue::{Space, SpaceStyle};
use std::f64::consts::FRAC_1_SQRT_2;

impl Voice<'_> {
    pub(in super::super) fn space(&mut self, s: Space) {
        let (chords, rumble) = match s.style {
            SpaceStyle::Cinematic => (1., 0.),
            SpaceStyle::Dark => (0., 1.),
            SpaceStyle::Hybrid => (FRAC_1_SQRT_2, FRAC_1_SQRT_2),
        };
        let speed = 0.25 + 1.25 * pct(s.drift);
        let depth = pct(s.depth);
        let shimmer = pct(s.shimmer);
        if chords > 0. {
            self.space_chords(chords * depth, chords * shimmer, speed);
        }
        if rumble > 0. {
            self.space_rumble(rumble * depth, rumble * shimmer, speed);
        }
    }

    // Keep a stable pitch in the middle. Spread a quieter, slightly
    // detuned copy to either side above the bass. The slider changes the
    // envelope clock only, so edits don't restart the underlying notes.
    fn pad(&mut self, stream: u64, hz: f64, speed: f64, gain: impl Fn(f64) -> f64) {
        let key = self.key(stream);
        let phase = roll(key);
        let times = [self.scene.start, self.scene.end];
        let amp = times.map(|t| gain(t * speed) * (0.64 + 0.36 * drift(t * speed, 7.3, key)));
        self.oscillator_block(times.map(|t| hz * t + phase), amp);
        if hz >= 130. {
            let side = self.key(stream + 32 + self.ch as u64 * 32);
            let sign = if self.ch == 0 { -1. } else { 1. };
            let detune = sign * hz * (0.0007 + 0.0016 * roll(side));
            let offset = roll(side ^ 1);
            let spread = times.map(|t| 0.54 + 0.62 * drift(t * speed, 6.1, side ^ 5));
            self.oscillator_block(
                times.map(|t| (hz + detune) * t + offset + 0.12 * (0.43 * t + phase * TAU).sin()),
                [amp[0] * spread[0], amp[1] * spread[1]],
            );
        }
    }

    fn space_chords(&mut self, depth: f64, shimmer: f64, speed: f64) {
        // D and A stay underneath the changing harmony. Let E, G, F and
        // C enter in pairs, with their higher octaves lingering behind.
        // E and F are opposite on the circle so they never clash.
        self.pad(1, 73.416, speed, |_| 0.057 * depth);
        self.pad(2, 110., speed, |_| 0.036 * depth);
        self.pad(3, 146.83, speed, |_| 0.027 * depth);
        self.pad(4, 220., speed, |_| 0.021 * shimmer);
        self.pad(5, 293.66, speed, |_| 0.019 * shimmer);
        let orbit = self.key(6);
        let angle = |t: f64| TAU * (roll(orbit) + t / 76. + 0.062 * drift(t, 12., orbit ^ 5));
        for (i, hz) in [164.81, 196., 174.61, 130.81].into_iter().enumerate() {
            let swell = |t| (angle(t) + TAU * 0.25 * i as f64).cos().max(0.);
            self.pad(7 + i as u64, hz, speed, |t| 0.041 * depth * swell(t));
            self.pad(11 + i as u64, 2. * hz, speed, |t| {
                0.032 * shimmer * swell((t - 2.4).max(0.))
            });
        }
        // Thin upper partials fade through one another independently
        // of the chord changes, with no struck attack or regular pulse.
        for (i, hz) in [440., 587.33, 880., 1174.66, 1318.51]
            .into_iter()
            .enumerate()
        {
            let key = self.key(20 + i as u64);
            self.pad(15 + i as u64, hz, speed, |t| {
                0.029 * shimmer * (440. / hz) * drift(t, 5. + 4. * roll(key), key).powi(2)
            });
        }
    }

    fn space_rumble(&mut self, depth: f64, shimmer: f64, speed: f64) {
        if depth > 0. {
            // Both ears share the low pressure and its resonances. Let
            // the more distant upper band move separately across the room.
            let swell = self.key(100);
            self.pressure(self.key(101), 54., |t| {
                0.181 * depth * (0.52 + 0.48 * drift(t * speed, 9.1, swell))
            });
            self.pressure(self.key(102 + self.ch as u64), 164., |t| {
                0.084 * depth * (0.34 + 0.66 * drift(t * speed, 6.7, swell ^ 1))
            });
            // A distant hiss above it, felt more than heard.
            self.pressure(self.key(104 + self.ch as u64), 540., |t| {
                0.011 * depth * drift(t * speed, 5.3, swell ^ 2)
            });
            for (i, (hz, gain)) in [
                (36.71, 0.083),
                (54.85, 0.055),
                (93.2, 0.043),
                (154.7, 0.022),
            ]
            .into_iter()
            .enumerate()
            {
                let key = self.key(110 + i as u64);
                let phase = TAU * roll(key);
                self.oscillator(
                    |t| hz * t + 0.85 * (t * 0.31 + phase).sin() + 0.31 * drift(t, 2.7, key),
                    |t| depth * gain * (0.36 + 0.64 * drift(t * speed, 7.1, key ^ 3)),
                );
            }
        }
        if shimmer == 0. {
            return;
        }
        // A faint, uneven transmission. The second arrival crosses to the
        // opposite side and disperses into a long, detuned tail.
        let period = 16. / speed;
        self.events(120, period, period * 1.3, 0.57, |v, h| {
            let hz = 235. + 197. * h.draw(3);
            let length = period * (0.59 + 0.39 * h.draw(4));
            let echo = balance(v.ch, 0.77 - 1.54 * h.draw(1));
            for (delay, ratio, gain) in [
                (0., 1., 0.043 * h.gain),
                (0.04, 1.003, 0.025 * h.gain),
                (0.13, 0.997, 0.020 * echo),
                (0.22, 2.013, 0.012 * echo),
            ] {
                let age = |t| (t - h.at) / length - delay;
                v.oscillator(
                    |t| hz * ratio * t + 1.8 * (age(t) * 4.2 + h.draw(5) * TAU).sin(),
                    |t| {
                        let u = age(t);
                        shimmer * gain * smooth(u / 0.24) * smooth((1. - u) / 0.71)
                    },
                );
            }
        });
    }
}
