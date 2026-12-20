use super::{Hit, TAU, Voice, drift, pct, roll, smooth};
use crate::ambient::catalogue::{
    Airplane, Cabin, Car, City, CoffeeShop, Fan, Library, Road, Spaceship, Speed, Train, Vinyl,
};

impl Voice<'_> {
    /// One distant phrase. Keep a talker's pitch and position consistent
    /// between syllables, changing the vowel and inflection each time.
    fn murmur(&mut self, h: Hit, amp: f64) {
        let pitch = 98. + 106. * h.draw(3);
        let spacing = 0.154 + h.draw(4) * 0.081;
        let count = 3 + (h.draw(5) * 5.) as u64;
        for i in 0..count {
            let at = h.at + i as f64 * spacing + h.draw(6 + i) * 0.043;
            let duration = spacing * (0.6 + 0.72 * h.draw(13 + i));
            if at >= self.scene.end || at + duration <= self.scene.start {
                continue;
            }

            let fundamental = pitch * (1. + 0.16 * h.draw(20 + i) - 0.024 * i as f64);
            let bend = if i == count - 1 {
                -0.13
            } else {
                0.18 * h.draw(27 + i) - 0.08
            };
            let vowel = 310. + 390. * h.draw(34 + i);
            let gain = amp * h.gain * (0.5 + 0.82 * h.draw(41 + i));
            // Broad formants fall off with distance. No recorded speech.
            for partial in 1_u32..=9 {
                let n = f64::from(partial);
                let hz = fundamental * n;
                let weight = 0.69 / n
                    + 0.67 / (1. + ((hz - vowel) / 115.).powi(2))
                    + 0.12 / (1. + ((hz - 1320.) / 195.).powi(2));
                self.oscillator(
                    |t| {
                        let age = t - at;
                        hz * age * (1. + 0.5 * bend * age / duration)
                            + h.draw(48 + u64::from(partial))
                    },
                    |t| {
                        let u = (t - at) / duration;
                        gain * weight * smooth(u * 3.7) * smooth((1. - u) * 2.)
                    },
                );
            }
        }
    }

    pub(super) fn coffee_shop(&mut self, s: CoffeeShop) {
        let crowd = pct(s.crowd);
        if s.chatter > 0 {
            for table in 0_u32..6 {
                let level = (6. * crowd - f64::from(table) + 1.).clamp(0., 1.);
                if level > 0. {
                    self.events(
                        2 + u64::from(table),
                        1.98 - 0.95 * crowd,
                        1.81,
                        0.81,
                        |v, h| {
                            v.murmur(h, level * pct(s.chatter) * 0.082);
                        },
                    );
                }
            }
        }
        self.events(8, 2.4, 1.1, 0.96, |v, h| {
            let hz = 1150. + 1630. * h.draw(3);
            let amp = 0.098 * pct(s.dishes) * h.gain;
            v.ring(h.at, hz, 0.104, amp);
            v.ring(h.at, hz * 1.52, 0.073, amp * 0.52);
            v.ring(h.at + 0.18, hz * 0.72, 0.074, amp * 0.75);
        });
        if s.machine > 0 {
            self.events(9, 13., 4.6, 0.91, |v, h| {
                let level = pct(s.machine) * h.gain;
                let pump = |t| {
                    let age = t - h.at;
                    level * smooth(age / 0.18) * smooth((3.86 - age) / 0.33)
                };
                v.oscillator(|t| t * 89., |t| pump(t) * 0.055);
                v.oscillator(|t| t * 178. + 0.19 * (t * 54.).sin(), |t| pump(t) * 0.025);
                v.texture(10, 620.0..2150., |t| {
                    let age = t - h.at;
                    0.051 * level * smooth((age - 2.73) / 0.3) * smooth((4.6 - age) / 1.23)
                });
                v.ring(h.at + 3.86, 312., 0.035, 0.052 * level);
            });
        }
    }

    pub(super) fn train(&mut self, s: Train) {
        let velocity = f64::from(s.speed) / 3.6;
        let load = (velocity / 40.).sqrt();
        let seed = self.key(1);
        let tunnel = |t| smooth((drift(t, 8., seed) - 0.58) * 3.1) * pct(s.tunnels);
        self.texture(2, 51.0..279., |t| {
            (0.028 + load * 0.052) * (1. + tunnel(t) * 0.34)
        });
        self.texture(3, 140.0..830., |t| 0.068 * tunnel(t));
        self.oscillator(
            |t| (36. + velocity * 0.73) * t,
            |t| pct(s.vibration) * (0.058 + 0.023 * (t * velocity).sin()),
        );
        // Two axles on each bogie and a fixed distance between rail joints.
        self.events(4, 24. / velocity, 16. / velocity + 0.33, 0., |v, h| {
            for distance in [0., 2.4, 13.2, 15.6] {
                let at = h.at + distance / velocity;
                let amp = pct(s.joints) * (0.51 + 0.39 * load);
                v.ring(at, 86., 0.053, amp * 0.168 * h.gain);
                v.ring(at, 329., 0.019, amp * 0.079 * h.gain);
                v.burst(Hit { at, ..h }, 0.089, 3900., amp * 0.152);
            }
        });
    }

    pub(super) fn airplane(&mut self, s: Airplane) {
        // The two turbines run at slightly different speeds. Share their
        // phase across the cabin, with more of the near engine in each ear.
        let engine = pct(s.engine);
        for side in 0..2 {
            let key = self.key(1 + side);
            let phase = TAU * roll(key);
            let fan_hz = 81. + 0.83 * side as f64;
            let position = if self.ch as u64 == side { 1. } else { 0.61 };
            let thrust = |t| engine * position * (0.82 + 0.28 * drift(t, 6.7, key));
            let shaft = |t: f64| {
                fan_hz * t + 0.89 * (0.56 * t + phase).sin() + 0.041 * (3.17 * t + phase).sin()
            };
            for (multiple, amp) in [(1., 0.101), (2., 0.052), (3., 0.023), (7., 0.009)] {
                self.oscillator(|t| multiple * shaft(t), |t| amp * thrust(t));
            }
            // The core spool turns independently of the fan.
            self.oscillator(
                |t| (147. + 1.13 * side as f64) * t + 0.7 * (t * 0.87 + phase).sin(),
                |t| 0.028 * thrust(t),
            );
        }
        let seed = self.key(3);
        let vent = |t| pct(s.air) * (0.77 + 0.27 * drift(t, 2.8, seed));
        self.texture(4, 140.0..510., |t| 0.071 * vent(t));
        self.texture(5, 720.0..1260., |t| 0.014 * vent(t));
        self.oscillator(|t| 117. * t + 0.18 * (t * 2.9).sin(), |t| 0.021 * vent(t));

        let bumps = pct(s.turbulence);
        if bumps > 0. {
            self.events(6, 8. - 6.4 * bumps, 2.32, 0.93, |v, h| {
                let pressure = |t| {
                    let age = t - h.at;
                    bumps * h.gain * smooth(age / 0.36) * smooth((2.3 - age) / 1.72)
                };
                v.texture(7, 45.0..98., |t| 0.12 * pressure(t));
                v.oscillator(
                    |t| t * 43. + 0.38 * (t * 11.).sin(),
                    |t| 0.064 * pressure(t),
                );
                v.ring(h.at + 0.39, 183., 0.052, 0.041 * bumps * h.gain);
            });
        }
    }

    pub(super) fn car(&mut self, s: Car) {
        let velocity = f64::from(s.speed);
        let seed = self.key(1);
        let road = match s.surface {
            Road::Asphalt => 62.0..270.,
            Road::Gravel => 85.0..620.,
            Road::Wet => 155.0..1460.,
        };
        self.texture(2, road, |t| {
            0.071 * (velocity / 120.).sqrt() * (0.73 + 0.41 * drift(t, 0.29, seed))
        });
        let engine = 32. + velocity * 0.46;
        for (harmonic, amp) in [(1., 0.099), (2., 0.06), (3., 0.028)] {
            self.oscillator(
                |t| (t * engine + 2.1 * (t * 0.73).sin()) * harmonic,
                |_| amp * pct(s.engine),
            );
        }
        if s.surface == Road::Gravel {
            self.events(3, 0.051, 0.12, 0.98, |v, h| {
                v.burst(h, 0.053, 2300., 0.072);
                v.ring(h.at, 107., 0.02, h.gain * 0.039);
            });
        }
        let rain = pct(s.rain);
        if rain > 0. {
            self.texture(4, 570.0..1560., |_| 0.039 * rain);
            self.events(5, 1. / (4. + rain * 47.), 0.09, 0.97, |v, h| {
                v.burst(h, 0.021, 8900., rain * 0.11);
                v.ring(h.at, 570. + 980. * h.draw(3), 0.012, h.gain * rain * 0.064);
            });
        }
    }

    pub(super) fn city(&mut self, s: City) {
        let near = 1. - 0.87 * pct(s.distance);
        let traffic = pct(s.traffic);
        let seed = self.key(4);
        self.texture(1, 68.0..284., |t| {
            0.076 * traffic * (0.61 + drift(t, 2.1, seed))
        });
        self.events(2, 1. / (0.06 + traffic * 0.48), 6., 0.96, |v, h| {
            let pass = |t: f64| {
                let age = t - h.at;
                let distance = 1. + (1.47 * (age - 3.)).powi(2);
                pct(s.vehicles) * near * h.gain * smooth(age) * smooth(6. - age) / distance
            };
            v.texture(3, 160.0..(395. + 1060. * near), |t| 0.11 * pass(t));
            let pitch = 98. + 107. * h.draw(5);
            v.oscillator(
                |t| {
                    let x = t - h.at - 3.;
                    pitch * (x - 0.086 * (1. + x * x).sqrt())
                },
                |t| pass(t) * 0.12,
            );
        });
        self.events(5, 15., 1.4, 0.86, |v, h| {
            let amp = pct(s.activity) * h.gain * 0.038;
            v.sweep(h.at, 0.53, 395., 386., amp);
            v.sweep(h.at, 0.57, 494., 482., amp * 0.77);
            v.sweep(h.at + 0.69, 0.21, 389., 382., amp * 0.65);
        });
    }

    pub(super) fn library(&mut self, s: Library) {
        self.texture(1, 69.0..141., |_| 0.024 * pct(s.room));
        self.tone(100., 0.022 * pct(s.room));
        self.events(2, 8.7, 1.16, 0.95, |v, h| {
            let page = |t: f64| {
                let age = t - h.at;
                (smooth(age / 0.2) * smooth((0.71 - age) / 0.42)
                    + 0.52 * smooth((age - 0.65) / 0.1) * smooth((1.1 - age) / 0.36))
                    * h.gain
                    * pct(s.pages)
            };
            v.texture(3, 570.0..2650., |t| 0.114 * page(t));
            v.burst(
                Hit {
                    at: h.at + 0.7,
                    ..h
                },
                0.12,
                2600.,
                0.095 * pct(s.pages),
            );
        });
        let seed = self.key(4);
        self.events(5, 0.156, 0.09, 0.73, |v, h| {
            let amp = pct(s.typing) * smooth((drift(h.at.max(0.), 1.8, seed) - 0.38) * 3.);
            v.burst(h, 0.046, 5800., 0.15 * amp);
            v.ring(h.at, 430. + 400. * h.draw(8), 0.013, amp * h.gain * 0.076);
        });
    }

    pub(super) fn fan(&mut self, s: Fan) {
        let shaft = f64::from(s.speed) / 60.;
        let blades = shaft * f64::from(s.blades);
        let phase = roll(self.seed) * TAU;
        let amp = |t: f64| 1. - pct(s.oscillation) * (0.38 + 0.38 * (TAU * t / 7.8 + phase).cos());
        self.texture(1, 85.0..(350. + 18. * shaft), |t| {
            0.077 * amp(t) * (0.35 + shaft / 44.)
        });
        self.oscillator(|t| t * blades, |t| 0.047 * amp(t));
        self.oscillator(|t| t * blades * 2., |t| 0.017 * amp(t));
        self.tone(100., 0.059 * pct(s.motor));
        self.tone(shaft * 2., 0.036 * pct(s.motor));
    }

    pub(super) fn cabin(&mut self, s: Cabin) {
        let seed = self.key(1);
        self.texture(3, 53.0..164., |t| {
            0.088 * pct(s.weather) * (0.27 + drift(t, 1.67, seed))
        });
        self.flame(pct(s.fire));
        self.crackles(pct(s.fire), 1.59, 0.88);
        self.events(6, 7.3, 0.78, 0.95, |v, h| {
            let amp = h.gain * pct(s.creaks);
            let hz = 193. + h.draw(3) * 181.;
            for n in 0..7 {
                let at = h.at + f64::from(n) * 0.054;
                let pitch = hz * (1. + f64::from(n) * 0.048);
                v.ring(at, pitch, 0.054, 0.051 * amp);
                v.sweep(at, 0.083, pitch * 2., pitch * 2.39, 0.026 * amp);
            }
        });
    }

    pub(super) fn vinyl(&mut self, s: Vinyl) {
        let hz = match s.speed {
            Speed::Lp => 5. / 9.,
            Speed::Single => 0.75,
            Speed::Shellac => 1.3,
        };
        let rumble = |t: f64| (TAU * t * hz).sin();
        self.filtered(
            1,
            |t| pct(s.surface) * (0.88 + 0.22 * rumble(t)),
            |f| {
                if f < 160. {
                    (0.025 * (f / 40.).min(1.).powi(2) * 1.24, true)
                } else if f < 1500. {
                    (0.032, true)
                } else {
                    (0.041 * (14_000. / f).min(1.).powi(2), false)
                }
            },
        );
        self.oscillator(|t| t * 50. + 0.045 * rumble(t), |_| 0.073 * pct(s.hum));
        self.tone(100., 0.022 * pct(s.hum));
        self.events(2, 1. / (7. + pct(s.crackle) * 96.), 0.017, 0.99, |v, h| {
            v.burst(
                h,
                0.004 + 0.011 * h.draw(7),
                16_000.,
                0.147 * pct(s.crackle) * h.draw(4),
            );
        });
        self.events(3, 1. / hz, 0.052, 0.03, |v, h| {
            v.burst(h, 0.025, 11_000., 0.29 * pct(s.dust));
            v.ring(h.at, 341., 0.008, 0.099 * h.gain * pct(s.dust));
        });
    }

    pub(super) fn spaceship(&mut self, s: Spaceship) {
        let seed = self.key(1);
        self.texture(2, 130.0..650., |t| {
            0.074 * pct(s.air) * (0.66 + 0.46 * drift(t, 3.8, seed))
        });
        for (hz, amp) in [(44., 0.092), (66.2, 0.063), (88.3, 0.041)] {
            self.oscillator(
                |t| hz * t + 0.83 * (t * 0.74).sin(),
                |t| amp * pct(s.engine) * (0.66 + 0.48 * drift(t, 2., seed)),
            );
        }
        self.oscillator(
            |t| t * 181. + 1.8 * (t * 7.).sin(),
            |t| pct(s.machinery) * (0.033 + 0.018 * (t * 17.).cos()),
        );
        self.events(4, 4.3, 1.45, 0.79, |v, h| {
            let amp = 0.056 * h.gain * pct(s.pulses);
            let hz = 330. * (1. + (3. * h.draw(5)).floor() * 0.5);
            v.ring(h.at, hz, 0.18, amp);
            v.ring(h.at + 0.28, hz * 1.5, 0.18, amp * 0.6);
        });
    }
}
