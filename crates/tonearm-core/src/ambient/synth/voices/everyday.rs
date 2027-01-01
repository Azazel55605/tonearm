use super::{Hit, Scene, TAU, Voice, drift, pct, pressure_band, roll, smooth};
use crate::ambient::catalogue::{Airplane, Cabin, Car, City, Fan, Fireplace, Road, Train};
use crate::ambient::{Rain, Surface};
mod coffee;
mod library;
mod spaceship;
mod speech;
mod vinyl;

impl Voice<'_> {
    pub(super) fn train(&mut self, s: Train) {
        let velocity = f64::from(s.speed) / 3.6;
        let load = (velocity / 40.).sqrt();
        let seed = self.key(1);
        let tunnel = |t| smooth((drift(t, 8., seed) - 0.58) * 3.1) * pct(s.tunnels);
        // The carriage cuts the upper rail wash more than a joint impact
        // conducted directly through the floor.
        self.texture(2, 51.0..194., |t| {
            (0.028 + load * 0.052) * (1. + tunnel(t) * 0.34)
        });
        self.texture(3, 140.0..505., |t| 0.061 * tunnel(t));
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
            let thrust = |t| engine * position * (0.7 + 0.46 * drift(t, 6.7, key));
            let shaft = |t: f64| {
                fan_hz * t
                    + 0.89 * (0.56 * t + phase).sin()
                    + 4.1 * (0.083 * t + 2. * phase).sin()
                    + 0.041 * (3.17 * t + phase).sin()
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
        // A shared return duct and softer air at the individual overhead
        // nozzles. The pressure is fairly constant even in turbulence.
        let duct = self.key(3);
        let nozzle = self.key(4 + self.ch as u64);
        let air = |t| pct(s.air) * (0.88 + 0.17 * drift(t, 5.2, duct));
        self.pressure(duct, 158., |t| 0.055 * air(t));
        self.pressure(nozzle, 345., |t| 0.042 * air(t));
        self.pressure(nozzle ^ 0x7b, 930., |t| {
            air(t) * (0.011 + 0.008 * drift(t, 0.81, nozzle))
        });

        let bumps = pct(s.turbulence);
        if bumps > 0. {
            self.sporadic(6, 8. - 6.4 * bumps, 2.32, |v, h| {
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
        let road_key = self.key(1);
        let speed = (velocity / 120.).sqrt();
        let road = match s.surface {
            Road::Asphalt => 54.0..164.,
            Road::Gravel => 70.0..268.,
            Road::Wet => 66.0..203.,
        };
        self.texture(2, road, |t| {
            0.063 * speed * (0.73 + 0.41 * drift(t, 0.29, road_key))
        });
        let engine = 32. + velocity * 0.46;
        // The driver eases on and off over gentle slopes. Revs and load move
        // together, a few percent over half a minute.
        let slope = TAU * roll(road_key ^ 0x51);
        let revs = |t: f64| {
            t * engine
                + 2.1 * (t * 0.73).sin()
                + 9.3 * (t * 0.19 + slope).sin()
                + 5.6 * (t * 0.31 + 2. * slope).sin()
        };
        let load = |t: f64| 0.84 + 0.2 * (t * 0.19 + slope).cos() + 0.1 * (t * 0.31).cos();
        for (harmonic, amp) in [(1., 0.099), (2., 0.06), (3., 0.028), (6., 0.007)] {
            self.oscillator(|t| revs(t) * harmonic, |t| amp * pct(s.engine) * load(t));
        }
        // Air over the cabin and tyre hiss, mostly kept out by the glass.
        let air = self.key(12 + self.ch as u64);
        self.pressure(air, 610., |t| {
            0.011 * speed * (0.7 + 0.6 * drift(t, 1.9, road_key ^ 0xa1))
        });
        // Seams and patches in the road: the front wheels, then the rear.
        self.sporadic(10, 520. / velocity, 0.4, |v, h| {
            let amp = h.gain * speed * (0.03 + 0.05 * h.draw(3).powi(2));
            for (at, level) in [(h.at, 1.), (h.at + 9.7 / velocity, 0.8)] {
                v.ring(at, 61. + 22. * h.draw(4), 0.034, amp * level);
                v.burst(Hit { at, ..h }, 0.05, 640., 0.3 * amp * level);
            }
        });
        if s.surface == Road::Gravel {
            self.events(3, 2.1 / velocity, 0.12, 0.98, |v, h| {
                v.burst(h, 0.053, 1050., 0.052);
                v.ring(h.at, 107., 0.02, h.gain * 0.039);
            });
        } else if s.surface == Road::Wet {
            // Water in the wheel arches swells in patches. It can stay on
            // the road after the rain on the glass has stopped.
            let tyre = self.key(6 + self.ch as u64);
            self.pressure(tyre, 332., |t| {
                speed * (0.034 + 0.065 * drift(t, 0.47 / speed, tyre).powi(2))
            });
            self.trickle(8, 123. * speed, 426., 0.074 * speed);
        }
        if s.rain > 0 {
            self.windshield(s.rain);
        }
    }

    fn windshield(&mut self, intensity: u8) {
        // Keep the window rain's wash and slow changes in density. The
        // laminated glass damps the treble and absorbs individual drops.
        let glass = Scene {
            seed: self.scene.seed ^ 0x47ac,
            ..*self.scene
        };
        let rain = Rain {
            surface: Surface::Window,
            intensity,
            distance: 81,
            variation: 42,
            drop_size: 78,
            droplets: 0,
            drips: 0,
            ..Rain::default()
        };
        let density = pct(intensity);
        glass.rain(self.out, self.ch, self.level * 0.57 * density.sqrt(), rain);

        // A brief pressure tap through the glass and a much softer patter
        // on its surface. Large drops spread out and sound duller.
        self.events(9, 1. / (4. + 116. * density), 0.039, 0.96, |v, h| {
            let wet = glass.rain_variation(h.at.max(0.), rain.variation);
            if h.draw(3) > wet * 0.76 {
                return;
            }
            let size = h.draw(4);
            let span = 0.014 + 0.024 * size;
            let mut glass = pressure_band(h.key, 730. - 365. * size);
            let mut spray = pressure_band(h.key ^ 0xa39, 1410. - 430. * size);
            let amp = density.sqrt() * h.gain * (0.034 + 0.114 * size * size);
            v.transient(h.at, span, amp, |t| {
                let left = 1. - t / span;
                smooth(t / 0.0011) * left.powi(2) * (glass(t) + 0.45 * left * spray(t))
            });
        });
    }

    pub(super) fn city(&mut self, s: City) {
        let near = 1. - 0.87 * pct(s.distance);
        let traffic = pct(s.traffic);
        let seed = self.key(4);
        self.texture(1, 68.0..284., |t| {
            0.076 * traffic * (0.61 + drift(t, 2.1, seed))
        });
        self.sporadic(2, 1. / (0.06 + traffic * 0.48), 9., |v, h| {
            // From a scooter to a bus: pitch, weight and how long it takes.
            let size = h.draw(6);
            let pace = 1.75 - 0.85 * size;
            let middle = 4.5;
            let pass = |t: f64| {
                let age = t - h.at;
                let distance = 1. + (pace * (age - middle)).powi(2);
                let ends = smooth(age / 1.5) * smooth((9. - age) / 1.5);
                pct(s.vehicles) * near * h.gain * ends / distance
            };
            let top = 395. + (1260. - 560. * size) * near;
            v.texture(3, (190. - 80. * size)..top, |t| {
                (0.085 + 0.045 * size) * pass(t)
            });
            let pitch = 168. - 94. * size + 24. * h.draw(5);
            let cycles = |t: f64| {
                let x = pace * (t - h.at - middle);
                pitch * (x / pace - 0.05 * (1. + x * x).sqrt())
            };
            v.oscillator(cycles, |t| pass(t) * 0.085);
            v.oscillator(|t| 2. * cycles(t), |t| pass(t) * 0.042);
        });
        self.sporadic(5, 95. - 62. * pct(s.activity), 2.1, |v, h| {
            v.horn(h, pct(s.activity) * (0.35 + 0.65 * near) * 0.05);
        });
    }

    /// Cars differ in pitch and in the interval of their two horns, and
    /// drivers in patience. Most of it arrives off the walls.
    fn horn(&mut self, h: Hit, amp: f64) {
        let low = 310. + 130. * h.draw(3);
        let interval = [1.19, 1.26, 1.34][(h.draw(4) * 3.) as usize];
        let beeps = [1, 1, 2, 2, 3][(h.draw(5) * 5.) as usize];
        let mut at = h.at;
        for i in 0..beeps {
            let long = if i + 1 == beeps { 0.5 } else { 0.1 };
            let length = 0.14 + long * h.draw(7 + i);
            for (root, level) in [(low, 1.), (low * interval, 0.8)] {
                for (multiple, gain) in [(1., 1.), (2., 0.5), (3., 0.22)] {
                    let hz = root * multiple;
                    let level = amp * h.gain * level * gain;
                    self.sweep(at, length, hz, hz * 0.992, level);
                    let wall = at + 0.07 + 0.06 * h.draw(12 + self.ch as u64);
                    self.sweep(wall, 1.5 * length, hz, hz * 0.99, 0.34 * level / multiple);
                }
            }
            at += length + 0.08 + 0.1 * h.draw(16 + i);
        }
    }

    pub(super) fn fan(&mut self, s: Fan) {
        let shaft = f64::from(s.speed) / 60.;
        let blades = shaft * f64::from(s.blades);
        let seed = self.seed;
        let phase = roll(seed) * TAU;
        let amp = |t: f64| 1. - pct(s.oscillation) * (0.38 + 0.38 * (TAU * t / 7.8 + phase).cos());
        // The rotor pushes a broad low wake. At the grille the smaller
        // eddies pulse with blade passage, including at the fastest RPM.
        // Evaluate this modulation per sample, above the block update rate.
        let grille = self.key(2 + self.ch as u64);
        let flow = 0.28 + shaft / 40.;
        self.pressure(self.key(1), 66. + 2.4 * shaft, |t| {
            0.072 * flow * amp(t) * (0.83 + 0.29 * drift(t, 0.52, seed))
        });
        let mut wake = pressure_band(grille, 141. + 5.3 * shaft);
        let mut edge = pressure_band(grille ^ 0x375, 418. + 10. * shaft);
        let start = amp(self.scene.start);
        let slope = (amp(self.scene.end) - start) / self.out.len() as f64;
        for (i, dst) in self.out.iter_mut().enumerate() {
            let t = (self.scene.frame + i as u64) as f64 / self.scene.rate;
            let pass = 1. + 0.34 * (TAU * t * blades).sin();
            let air = 0.075 * wake(t) + 0.036 * pass * edge(t);
            *dst += self.level * flow * (start + slope * i as f64) * pass * air;
        }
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
        // Keep the fireplace's balance of flame, fractures, embers and
        // pops as the hearth level changes.
        if s.fire > 0 {
            let mut hearth = Voice {
                level: self.level * pct(s.fire),
                out: self.out,
                ..*self
            };
            hearth.fireplace(Fireplace::default());
        }
        self.sporadic(6, 26., 2.2, |v, h| v.creak(h, pct(s.creaks)));
    }

    /// Wood sticks, then slips. The joint lets go in a run of little jerks
    /// that speeds up or dies away, each with a slightly different pitch.
    fn creak(&mut self, h: Hit, amount: f64) {
        let hz = 178. + 205. * h.draw(3);
        let count = 4 + (9. * h.draw(4)) as u64;
        let bend = 0.34 * (h.draw(5) - 0.42);
        let quicken = 0.5 + 1.1 * h.draw(6);
        let mut at = h.at;
        for n in 0..count {
            let slip = h.detail(n, at - h.at);
            let u = n as f64 / count as f64;
            let swell = smooth((u + 0.2) / 0.45) * smooth((1.15 - u) / 0.6);
            let amp = amount * slip.gain * swell * (0.35 + 0.65 * slip.draw(3));
            let pitch = hz * (1. + bend * u) * (0.965 + 0.07 * slip.draw(4));
            self.ring(at, pitch, 0.031, 0.056 * amp);
            self.ring(at, pitch * 2.37, 0.014, 0.034 * amp);
            self.burst(slip, 0.021, 2100., 0.026 * amp);
            let gap = 0.03 + 0.085 * slip.draw(5).powi(2);
            at += gap * (1. + (quicken - 1.) * u);
        }
    }
}
