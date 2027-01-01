use super::{Hit, TAU, Voice, drift, noise_band, pct, pressure_band, smooth};
use crate::ambient::catalogue::{Cave, River, Underwater, Waterfall};

impl Voice<'_> {
    /// A little pocket of entrained air lasts only a few cycles. Vary its
    /// size and damping independently, with a much smaller secondary cavity.
    fn ripple_body(h: Hit, centre: f64, amp: f64) -> (f64, f64, f64) {
        let hz = centre * (0.54 + 1.52 * h.draw(3).powi(2));
        let tau = (1.45 + 2.85 * h.draw(4)) / hz;
        let gain = h.gain * amp * (0.28 + 0.94 * h.draw(5).powi(2));
        (hz, tau, gain)
    }

    fn ripple(&mut self, h: Hit, centre: f64, amp: f64) {
        let (hz, tau, gain) = Self::ripple_body(h, centre, amp);
        self.ring(h.at, hz, tau, gain);
        self.ring(
            h.at + 0.55 * tau,
            hz * (1.32 + 0.6 * h.draw(6)),
            tau * 0.54,
            gain * 0.57,
        );
    }

    /// Many overlapping short resonances make the running water. The
    /// smaller, brighter ones come and go in streaks over individual stones.
    pub(in super::super) fn trickle(&mut self, stream: u64, rate: f64, centre: f64, amp: f64) {
        self.running_water(stream, rate, centre, amp, 0.);
    }

    fn running_water(&mut self, stream: u64, rate: f64, centre: f64, amp: f64, echo: f64) {
        if amp == 0. {
            return;
        }
        let key = self.key(stream + 10);
        // Only revisit ripples that can still ring. Six decay constants
        // at the lowest possible pitch bound both parts of the sound.
        let tail = 6. * 4.3 / (centre * 0.68 * 0.54);
        let source = |h: Hit| {
            let time = h.at + 1.;
            let current = drift(time, 0.14, key);
            let size = centre * (0.68 + 0.63 * drift(time, 0.23, key ^ 0x37a));
            (size, amp * (0.45 + current))
        };
        let direct = 1. - 0.43 * echo.powi(2);
        self.events(stream, 1. / rate, tail, 0.99, |v, h| {
            let (size, force) = source(h);
            v.ripple(h, size, force * direct);
        });
        if echo == 0. {
            return;
        }

        // Reflect the same ripples off both walls. Each ear gets a different
        // path length. Later arrivals scatter and lose their upper partials.
        let wall = self.key(5 + self.ch as u64);
        // Concentrate the paths near the start of the decay, where most
        // of the energy is. Keep the work per block fixed in a large room.
        for i in 0..8 {
            let x = (i as f64 + 0.18 + 0.64 * super::super::roll(wall ^ i)) / 8.;
            let age = x * x * (0.25 + 0.75 * x);
            let delay = 0.013 + Self::chamber_decay(echo) * age;
            let scatter = 0.001 + 0.034 * x;
            let wet = 0.58 * echo * (1. - age).powi(3);
            self.events_after(stream, 1. / rate, tail + scatter, 0.99, delay, |v, h| {
                let (size, force) = source(h);
                let (hz, tau, gain) = Self::ripple_body(h, size, force);
                let arrival = h.at + delay + scatter * h.draw(10 + i);
                let damping = 1. / (1. + age * (hz / 430.).powi(2));
                v.ring(arrival, hz, tau, gain * wet * damping);
            });
        }
    }

    pub(in super::super) fn river(&mut self, s: River) {
        let flow = pct(s.flow);
        let depth = pct(s.depth);
        let rough = pct(s.turbulence);
        let rocks = pct(s.rocks);
        // Shallow slow streams have barely any underlying roar. Let separate
        // rivulets carry the flow even with bubbles and rocks turned down.
        let force = flow * (0.62 * depth + 0.38 * rough);
        let seed = self.key(1);
        self.texture(2, (210. - depth * 155.)..(850. - depth * 490.), |t| {
            0.101 * force * (0.84 + 0.32 * drift(t, 0.42, seed))
        });
        // The small ripples carry more of the sound in a shallow brook.
        let shallow = (1. - depth) * (1. - rough);
        self.trickle(
            3,
            133. + 182. * flow,
            910. - depth * 460.,
            (0.123 + 0.094 * shallow) * flow.sqrt(),
        );
        self.trickle(
            4,
            97. + 157. * flow,
            1690. - depth * 610.,
            (0.103 + 0.073 * shallow) * rocks.sqrt(),
        );
        self.trickle(
            5,
            28. + 77. * flow,
            570. - depth * 234.,
            0.114 * pct(s.bubbles),
        );

        if rocks > 0. {
            self.events(6, 1. / (21. + 74. * flow), 0.083, 0.99, |v, h| {
                let splash = rocks * (0.4 + rough) * (0.23 + h.draw(3));
                v.burst(
                    h,
                    0.018 + 0.06 * h.draw(4),
                    3900. + 6600. * h.draw(5),
                    0.088 * splash,
                );
            });
        }
    }

    pub(in super::super) fn waterfall(&mut self, s: Waterfall) {
        let height = pct(s.height);
        let near = 1. - pct(s.distance) * 0.9;
        let seed = self.key(1);
        let power = pct(s.strength).sqrt();
        // Close up, many simultaneous impacts give a nearly constant roar.
        // In the distance the original, slower changes can still carry.
        let distant = smooth((pct(s.distance) - 0.65) / 0.25);
        let body = 0.032 + 0.348 * distant;
        let spray = 0.07 + 0.76 * distant;
        self.texture(2, (157. - height * 105.)..(420. + near * 480.), |t| {
            0.142 * power * (0.93 + body * (drift(t, 1.4, seed) - 0.5))
        });
        self.texture(3, 850.0..(1340. + 1820. * near), |t| {
            0.14 * pct(s.spray) * near * (0.865 + spray * (drift(t, 0.19, seed ^ 0x39) - 0.5))
        });
        let pool = power * (1. - height) * near;
        self.trickle(7, 148., 780., pool * 0.081 * (1. - distant));
        if distant > 0. && pool > 0. {
            // Keep the distant wash and the pool in Across the valley intact.
            self.events(14, 1. / 24., 0.23, 0.99, |v, h| {
                let hz = 630. * (0.37 + h.draw(5) * 1.45);
                let duration = 0.016 + 0.077 * h.draw(4);
                let amp = h.gain * (pool * 0.91 * distant) * (0.035 + 0.089 * h.draw(6));
                v.sweep(h.at, duration, hz, hz * (1.12 + h.draw(7) * 0.48), amp);
                v.ring(h.at, hz * 1.14, duration * 0.4, amp * 0.66);
            });
        }
    }

    pub(in super::super) fn underwater(&mut self, s: Underwater) {
        let seed = self.key(1);
        let depth = pct(s.depth);
        let surface = 1. - depth;
        let side = self.key(2 + self.ch as u64);
        // The slow shared current is felt across both ears. The diffuse
        // wash and the smaller eddies recede at different rates with depth.
        let current = pct(s.current);
        let waves = pct(s.waves);
        let swell = |t| 0.5 + 0.5 * (TAU * t / 8.1 + drift(t, 5., seed)).sin();
        self.pressure(seed, 52. + 39. * surface, |t| {
            current * (0.101 + 0.085 * drift(t, 0.97, seed ^ 0x35))
        });
        self.pressure(side, 94. + 125. * surface, |t| {
            waves * (0.081 + 0.079 * surface) * swell(t)
        });
        self.pressure(side ^ 0x462, 143. + 218. * surface, |t| {
            current * (0.028 + 0.05 * surface) * (0.58 + 0.72 * drift(t, 0.56, side))
        });
        self.pressure(side ^ 0x714, 254. + 410. * surface, |t| {
            let eddies = current * drift(t, 0.42, side ^ 0xc36) + waves * swell(t);
            (0.004 + 0.048 * surface) * eddies
        });
        // A trace of light water near the surface. It carries the sound on
        // small speakers, which leave out nearly everything below it.
        self.pressure(side ^ 0x9d5, 560. + 420. * surface, |t| {
            let glint = current * drift(t, 0.31, side ^ 0x71) + waves * swell(t);
            (0.0035 + 0.011 * surface) * glint
        });

        let air = pct(s.bubbles);
        if air > 0. {
            // Bubbles escape in little clouds. The smaller bubbles at the
            // end are quieter, and the water damps the high partials first.
            self.sporadic(4, 0.44 + 1.23 * (1. - air), 1.12, |v, h| {
                let count = 4 + (8. * h.draw(3)) as u64;
                let centre =
                    (105. + 104. * surface + 144. * surface.powi(2)) * (0.78 + 0.56 * h.draw(4));
                let mut cloud = pressure_band(h.key, 1.18 * centre);
                v.transient(h.at, 0.65, 0.083 * air * h.gain, |t| {
                    smooth(t / 0.09) * smooth((0.65 - t) / 0.56) * cloud(t)
                });
                for i in 0..count {
                    let x = i as f64 / count as f64;
                    let p = h.detail(i, 0.52 * x * x + 0.069 * h.draw(5 + i));
                    let hz = centre * (0.8 + 0.45 * p.draw(3) + 0.48 * x);
                    let tau = (1.82 + p.draw(4) * 1.87) / hz;
                    let amp = air * p.gain * (0.068 + 0.137 * p.draw(5)) * (1. - x * 0.55);
                    v.ring(p.at, hz, tau, amp);
                    v.ring(
                        p.at + tau * 0.32,
                        hz * 1.57,
                        tau * 0.68,
                        amp * (0.12 + 0.39 * surface),
                    );
                }
            });
        }
    }

    fn chamber_decay(echo: f64) -> f64 {
        // Open up the very top of the resonance control for Vast chamber.
        0.46 + 2.38 * echo + 2.04 * smooth((echo - 0.8) / 0.2)
    }

    /// A drip hitting a pool, heard first directly, then through several
    /// short scattered paths. The room tail is diffuse and darkens with age.
    fn drip(&mut self, h: Hit, amp: f64, echo: f64) {
        let pitch = 680. + 735. * h.draw(3);
        self.burst(h, 0.026, pitch * 5., amp * 0.57);
        self.ripple(h.detail(0, 0.002), pitch, amp * 1.6);
        self.ripple(h.detail(1, 0.009), pitch * 0.62, amp * 0.92);
        self.burst(h.detail(2, 0.013), 0.083, 3270., 0.37 * amp);
        if echo == 0. {
            return;
        }
        let wall = self.key(5 + self.ch as u64);
        for i in 0..7 {
            let path = h.detail(i + 3, 0.);
            let delay = 0.013 + 0.018 * (i as f64 + path.draw(3)) * (0.48 + echo);
            let gain = amp * echo * 0.54 / (1. + 0.42 * i as f64);
            let reflected = h.detail(0, delay + 0.009 * super::super::roll(wall ^ i));
            self.ripple(reflected, pitch, gain);
        }
        let length = Self::chamber_decay(echo);
        let mut body = noise_band(wall ^ h.key, 880.);
        let mut splash = noise_band(wall ^ h.key ^ 0x251, 3.2 * pitch);
        self.transient(h.at + 0.027, length, amp * h.gain * echo, |t| {
            let decay = 1. - t / length;
            0.69 * smooth(t / 0.048) * decay.powi(3) * (body(t) + 0.65 * decay.powi(5) * splash(t))
        });
    }

    pub(in super::super) fn cave(&mut self, s: Cave) {
        let echo = pct(s.resonance);
        let stream = pct(s.stream);
        self.running_water(2, 69. + 83. * stream, 500., 0.108 * stream.sqrt(), echo);
        self.running_water(3, 95., 910., 0.055 * stream.sqrt(), echo);
        if s.drips > 0 {
            // Include the optional second drop and its reflection delay.
            let tail = Self::chamber_decay(echo) + 0.43;
            self.sporadic(4, f64::from(s.interval), tail, |v, h| {
                let amp = 0.265 * pct(s.drips) * (0.61 + 0.48 * h.draw(4));
                v.drip(h, amp, echo);
                if h.draw(5) < 0.44 {
                    v.drip(h.detail(19, 0.16 + 0.24 * h.draw(6)), amp * 0.49, echo);
                }
            });
        }
    }
}
