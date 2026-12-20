use super::{Hit, TAU, Voice, drift, noise, pct, smooth};
use crate::ambient::catalogue::{Snowstorm, Thunderstorm};

mod water;
mod wildlife;

/// Short noisy details, such as a wing beat or contact between leaves.
fn noise_band(key: u64, rate: f64) -> impl FnMut(f64) -> f64 {
    spline(rate, move |index| {
        let base = key.wrapping_add(index);
        let knots: [f64; 5] = std::array::from_fn(|i| noise(base.wrapping_add(i as u64)));
        std::array::from_fn(|i| knots[i + 1] - knots[i])
    })
}

/// For exposed, sustained sounds the changing variance between random
/// knots can be audible as a buzz at the knot rate. Excite the band at
/// ten times its centre frequency and smooth *before* interpolation.
fn pressure_band(key: u64, centre: f64) -> impl FnMut(f64) -> f64 {
    // First difference of the order-eight binomial filter. Antisymmetric
    // taps remove DC. The scale matches the RMS of the other noise bands.
    let seed = key.wrapping_mul(0x632b_e59b_d9b4_e019);
    spline(10. * centre, move |index| {
        let base = seed.wrapping_add(index);
        let x: [f64; 13] = std::array::from_fn(|i| noise(base.wrapping_add(i as u64)));
        std::array::from_fn(|i| {
            ((x[i + 9] - x[i])
                + 7. * (x[i + 8] - x[i + 1])
                + 20. * (x[i + 7] - x[i + 2])
                + 28. * (x[i + 6] - x[i + 3])
                + 14. * (x[i + 5] - x[i + 4]))
                / 80.
        })
    })
}

/// Cache one cubic B-spline segment. Deriving its knots from absolute
/// indices also reconstructs the filter history after any range seek.
fn spline(rate: f64, knots: impl Fn(u64) -> [f64; 4]) -> impl FnMut(f64) -> f64 {
    let mut last = u64::MAX;
    let mut coefficients = [0.; 4];
    move |time| {
        let position = time * rate;
        let index = position as u64;
        if index != last {
            last = index;
            let [w, x, y, z] = knots(index);
            coefficients = [
                w + 4. * x + y,
                3. * (y - w),
                3. * (w - 2. * x + y),
                z - w + 3. * (x - y),
            ];
        }
        let [a, b, c, d] = coefficients;
        let fraction = position.fract();
        (a + fraction * (b + fraction * (c + fraction * d))) / 6.
    }
}

impl Hit {
    /// Give a detail its own stream, keeping its location within the scene.
    fn detail(self, i: u64, delay: f64) -> Self {
        Self {
            key: self.key ^ (i + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15),
            at: self.at + delay,
            ..self
        }
    }
}

impl Voice<'_> {
    fn pressure(&mut self, seed: u64, centre: f64, gain: impl Fn(f64) -> f64) {
        let start = gain(self.scene.start) * self.level;
        let step = (gain(self.scene.end) * self.level - start) / self.out.len() as f64;
        if start == 0. && step == 0. {
            return;
        }
        let mut band = pressure_band(seed, centre);
        for (i, dst) in self.out.iter_mut().enumerate() {
            let time = (self.scene.frame + i as u64) as f64 / self.scene.rate;
            *dst += (start + step * i as f64) * band(time);
        }
    }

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
        self.oscillator(
            |t| t * 480. + 23. * (t * 2.9).sin(),
            |t| pct(s.gusts) * 0.021 * open * gust(t),
        );
    }
}

#[test]
fn pressure_brightness_stays_even_across_interpolation_phases() {
    // Measure brightness at 16 phases of the noise clock. With unsmoothed
    // knots the signal gets brighter at the same point in every interval.
    let mut band = pressure_band(0x71a1, 50.);
    let mut energy = [0.; 16];
    let mut last = band(0.);
    for interval in 0..4096 {
        for (phase, power) in energy.iter_mut().enumerate() {
            let t = (f64::from(interval) + (phase + 1) as f64 / 16.) / 500.;
            let sample = band(t);
            *power += (sample - last).powi(2);
            last = sample;
        }
    }
    let mean = energy.iter().sum::<f64>() / 16.;
    assert!(energy.iter().all(|e| (e - mean).abs() < 0.06 * mean));
}
