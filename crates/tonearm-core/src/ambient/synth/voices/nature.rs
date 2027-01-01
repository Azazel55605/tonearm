use super::{Hit, TAU, Voice, drift, noise_band, pct, pressure_band, smooth, whistle};
use crate::ambient::catalogue::{Snowstorm, Thunderstorm};

mod water;
mod wildlife;

impl Voice<'_> {
    fn lightning(&mut self, h: Hit, power: f64, near: f64) {
        // A handful of arrivals spread the sharp edge along the bolt. The
        // upper bands fall away much faster with distance than the bass.
        for i in 0..6 {
            let delay = i as f64 * (0.012 + 0.064 * h.draw(3 + i));
            let crack = h.detail(i, delay);
            let amp = power * near.powi(2) * (0.205 - 0.018 * i as f64);
            let length = 0.32 + 0.22 * crack.draw(4);
            let mut tear = pressure_band(crack.key, 380. + 1260. * crack.draw(5));
            self.transient(crack.at, length, amp * h.gain, |t| {
                smooth(t / 0.008) * (1. - t / length).powi(3) * tear(t)
            });
        }
        let mut front = pressure_band(h.key, 43.);
        let mut body = pressure_band(h.key ^ 0x3c7b, 97.);
        let mut growl = pressure_band(h.key ^ 0x847b, 215.);
        let attack = 0.026 + 0.13 * (1. - near).powi(2);
        self.transient(h.at, 2.24, power, |t| {
            let boom = smooth(t / attack) * smooth((2.24 - t) / 2.);
            boom * (0.435 * front(t) + 0.16 * body(t) + 0.09 * growl(t) * smooth(1. - t))
        });
    }

    /// Returns from terrain at increasing distances. Reuse the strike's
    /// pressure bands so the reflections follow the bolt. The high crack
    /// scatters first and only the lower growl reaches the far ridges.
    fn thunder_reflections(&mut self, h: Hit, length: f64, power: f64) {
        let reach = 0.48 * length;
        for i in 0..12 {
            let path = h.detail(20 + i, 0.);
            let x = (i as f64 + 0.23 + 0.54 * path.draw(3)) / 12.;
            let side = path.draw(4 + self.ch as u64);
            let delay = 0.083 + reach * x * x + (0.025 + 0.14 * x) * side;
            let duration = (length - delay).min(2.24);
            let gain = power * (1. - 0.65 * x) * (0.85 + 0.57 * path.draw(6));
            let mut body = pressure_band(h.key ^ 0x3c7b, 97.);
            let mut growl = pressure_band(h.key ^ 0x847b, 215.);
            let crack = h.detail(i % 6, 0.);
            let mut tear = pressure_band(crack.key, 380. + 1260. * crack.draw(5));
            self.transient(h.at + delay, duration, gain, |t| {
                let swell = smooth(t / (0.047 + 0.36 * x)) * smooth(1. - t / duration);
                let scatter = smooth(1. - t / 1.24) * (1. - x).powi(2);
                swell * (0.071 * body(t) + 0.064 * growl(t) + 0.048 * scatter * tear(t))
            });
        }
    }

    fn rolling_thunder(&mut self, h: Hit, length: f64, power: f64) {
        // Keep the low pressure wave centred. Later reflections move
        // independently in each ear, with a second swell after the impact.
        let side = h.detail(12 + self.ch as u64, 0.).key;
        let envelope = |time: f64| {
            let t = time - h.at;
            let u = t / length;
            power * smooth(t / 0.83) * smooth((1. - u) / 0.44) * (1. - 0.59 * u)
        };
        self.pressure(h.key ^ 0xc98e, 47., |time| {
            let t = (time - h.at).max(0.);
            let swell = drift(t, 1.86, h.key ^ 0x32);
            envelope(time) * (0.121 + 0.143 * swell)
        });
        self.pressure(side, 102., |time| {
            let t = (time - h.at).max(0.);
            let echoes = drift(t, 0.91, side ^ 0x2da);
            envelope(time) * (0.059 + 0.114 * echoes)
        });
        self.pressure(side ^ 0x15fe, 238., |time| {
            let t = (time - h.at).max(0.);
            let ridges = drift(t, 0.38, side ^ 0x2e);
            envelope(time) * (0.018 + 0.054 * ridges) * (1. - t / length)
        });
    }

    pub(super) fn thunderstorm(&mut self, s: Thunderstorm) {
        let near = 1. - pct(s.distance);
        let storm = pct(s.intensity);
        let seed = self.key(1);
        self.texture(3, 230.0..2830., |t| {
            0.099 * pct(s.rain) * (0.58 + 0.68 * storm * drift(t, 0.44, seed ^ 0x38))
        });
        if s.intensity == 0 {
            return;
        }
        let interval = f64::from(s.interval);
        let roll = pct(s.roll);
        // Blend in the exposed echoes continuously as the rain clears.
        let clear = 1. - smooth(pct(s.rain) / 0.15);
        // Leave headroom for a close crack over rain and earlier rumbles.
        // Shape the intensity control once, keeping the waveform linear.
        let power = storm.sqrt() * (1. - 0.2 * storm) * (0.71 + 0.29 * near);
        self.events(4, interval, 2.5 + 22. * roll, 0.65, |v, h| {
            v.lightning(h, power, near);
            let length = 2.5 + roll * (17. + 5. * h.draw(10));
            // Overlapping storms should not get louder with every new bolt.
            let overlap = (length / interval).max(1.).sqrt();
            if clear > 0. {
                v.thunder_reflections(h, length, power * clear / overlap);
            }
            v.rolling_thunder(h, length, power / overlap);
        });
    }

    pub(super) fn snowstorm(&mut self, s: Snowstorm) {
        let open = 1. - 0.92 * pct(s.shelter);
        let seed = self.key(1);
        let gust = |t| 0.68 * pct(s.wind) + 0.58 * pct(s.gusts) * drift(t, 2.1, seed);
        self.texture(2, 45.0..(125. + 256. * open), |t| 0.12 * gust(t));
        self.texture(3, 720.0..2650., |t| {
            0.084 * pct(s.snow) * open * (0.22 + gust(t)) * (0.59 + drift(t, 0.06, seed ^ 0xe))
        });
        // The wind finds a gap now and then, and sings higher as it builds.
        self.sporadic(4, 7.5, 6.8, |v, h| {
            let span = 2.9 + 3.9 * h.draw(3);
            let hz = 360. + 190. * h.draw(4);
            let sing = |t: f64| whistle(t - h.at, span, hz, 0.35 + 0.35 * h.draw(5), h.key);
            let amp = pct(s.gusts) * 0.046 * open * h.gain;
            v.oscillator(|t| sing(t).0, |t| amp * sing(t).1 * (0.5 + 0.5 * gust(t)));
            v.oscillator(|t| 2. * sing(t).0, |t| 0.1 * amp * sing(t).1);
        });
    }
}
