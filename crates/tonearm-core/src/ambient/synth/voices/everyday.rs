use super::{Hit, Scene, TAU, Voice, drift, pct, pressure_band, roll, smooth};
use crate::ambient::catalogue::{Airplane, Cabin, Car, City, Fan, Fireplace, Road, Train};
use crate::ambient::{Rain, Surface};
mod coffee;
mod library;
mod spaceship;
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
        // A shared return duct and softer air at the individual overhead
        // nozzles. The pressure is fairly constant even in turbulence.
        let duct = self.key(3);
        let nozzle = self.key(4 + self.ch as u64);
        let air = |t| pct(s.air) * (0.88 + 0.17 * drift(t, 5.2, duct));
        self.pressure(duct, 158., |t| 0.055 * air(t));
        self.pressure(nozzle, 345., |t| 0.042 * air(t));
        self.pressure(nozzle ^ 0x7b, 930., |t| {
            air(t) * (0.008 + 0.006 * drift(t, 0.81, nozzle))
        });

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
        for (harmonic, amp) in [(1., 0.099), (2., 0.06), (3., 0.028)] {
            self.oscillator(
                |t| (t * engine + 2.1 * (t * 0.73).sin()) * harmonic,
                |_| amp * pct(s.engine),
            );
        }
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
            let air = 0.075 * wake(t) + 0.029 * pass * edge(t);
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
}
